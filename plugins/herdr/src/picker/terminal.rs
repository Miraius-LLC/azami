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

use super::{Activity, PickerAgent, bundled::TeamRow};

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

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum PaneState {
    Ready,
    Seated,
    NoAgent,
    Stale,
    #[default]
    Unavailable,
    SessionChanged,
    RepoUnverified,
    SharedServerDisconnected,
}

impl PaneState {
    pub(super) fn selection_help(self) -> Option<&'static str> {
        match self {
            Self::Ready => None,
            Self::Seated => Some("herdr-picker-seated-window-help"),
            Self::NoAgent => Some("herdr-picker-no-agent-help"),
            Self::Stale => Some("herdr-picker-stale-help"),
            Self::Unavailable => Some("herdr-picker-unavailable-help"),
            Self::SessionChanged => Some("herdr-picker-session-changed-help"),
            Self::RepoUnverified => Some("herdr-picker-repo-unverified-help"),
            Self::SharedServerDisconnected => Some("cli-pane-shared-server-disconnected"),
        }
    }
}

pub(super) const OUTSIDE_SEATS_GROUP: &str = "other-seats";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeatMark {
    Coordinator,
    Member,
    Remove,
    Changed,
}

impl SeatMark {
    fn label(self) -> &'static str {
        match self {
            Self::Coordinator => "herdr-picker-mark-coordinator",
            Self::Member => "herdr-picker-mark-member",
            Self::Remove => "herdr-picker-mark-remove",
            Self::Changed => "herdr-picker-seat-changed",
        }
    }
}

pub struct Pane<'a> {
    pub member: Option<&'a super::bundled::Member>,
    pub label: &'a str,
    pub state: PaneState,
    pub activity: Activity,
    pub agent: Option<PickerAgent>,
    pub group: Option<(&'a str, &'a str)>,
    pub source: bool,
    pub visible: bool,
    pub blocked_by_task: bool,
    pub planned_role: Option<SeatMark>,
    pub planned_seat: Option<&'a str>,
}

pub struct Seat<'a> {
    pub run_id: &'a str,
    pub member_id: &'a str,
    pub role: &'a str,
    pub team_name: Option<&'a str>,
}

pub struct MemberPlace<'a> {
    pub node_display_name: Option<&'a str>,
}

#[derive(Clone, Copy, Default)]
pub enum MemberActivity {
    Stale,
    Available(Activity),
    #[default]
    Unavailable,
}

impl MemberActivity {
    /// Prefer stale continuity over any reported activity on the old observation.
    pub fn observed(continuity: &str, available: bool, activity: Option<&str>) -> Self {
        if continuity == "stale" {
            Self::Stale
        } else if available {
            Self::Available(Activity::observed(activity))
        } else {
            Self::Unavailable
        }
    }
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
    pub activity_visible: bool,
    pub members: Option<Vec<Member<'a>>>,
    pub vacant_roles: &'a [String],
}

pub struct Teams<'a> {
    pub rows: &'a [TeamRow],
    pub focus: usize,
    pub has_more: bool,
    pub detail: Option<Team<'a>>,
    pub loaded: bool,
    pub loading: bool,
}

pub struct Draft<'a> {
    pub focus: usize,
    pub path: &'a str,
    pub name: &'a str,
    pub can_pick: bool,
    pub can_review: bool,
}

pub struct ReviewBody {
    pub lines: Vec<String>,
    pub help: String,
    pub first_heading: Option<&'static str>,
}

pub struct Review<'a> {
    pub active: bool,
    pub title: Option<&'static str>,
    pub status: Option<&'static str>,
    pub fits: bool,
    pub scroll: usize,
    pub editing: bool,
    pub show_message: bool,
    pub render: &'a dyn Fn(usize, u16) -> Option<ReviewBody>,
}

pub struct View<'a> {
    pub tab: Tab,
    pub header: &'static str,
    pub panes: Vec<Pane<'a>>,
    pub seats: Vec<Seat<'a>>,
    pub team_index: usize,
    pub team: Option<Team<'a>>,
    pub teams: Teams<'a>,
    pub settings: Option<&'a super::bundled::SettingsDetails>,
    pub draft: Draft<'a>,
    pub review: Review<'a>,
    pub enrolled: bool,
    pub loading: bool,
    pub can_close: bool,
    pub button: Option<super::controls::Button>,
    pub message: Option<&'static str>,
    pub pane_message: Option<&'static str>,
    pub pane_read_timed_out: bool,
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
    const ORDER: [&str; 9] = ["←→", "↑↓", "space", "Tab", "↵", "l", "r", "n", "q"];
    let mut shortcuts: Vec<_> = (!popup.review.editing && !(draft && popup.button.is_some()))
        .then_some(tabs)
        .into_iter()
        .chain(help.split("  "))
        .filter_map(|item| item.split_once(' '))
        .filter(|(key, _)| match *key {
            "m" if popup.tab == Tab::Teams => popup.teams.has_more,
            "↵" | "↑↓" if popup.tab == Tab::Teams => !popup.teams.rows.is_empty(),
            "t" => popup.seats.len() > 1 && !popup.loading,
            "space" if draft => !popup.loading && popup.draft.can_pick,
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
                .take(usize::from(p.h.saturating_sub(3)))
                .collect();
            let content_height = usize::from(p.h - 2) - warning.len();
            if let Some(ReviewBody {
                mut lines,
                help,
                first_heading,
            }) = (popup.review.render)(content_height, p.w - 4)
            {
                let title = t(popup.review.title.unwrap_or("herdr-picker-tab-picker"));
                let state = popup.review.status.map_or_else(String::new, t);
                canvas.panel(p, &title, &state)?;
                // A scrolled review keeps its leading detail in view.
                let skip = usize::from(
                    popup.review.scroll == 0
                        && !lines.is_empty()
                        && first_heading.is_some()
                        && first_heading == popup.review.title,
                );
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
    if popup.button.is_some() {
        "herdr-picker-action-help"
    } else if popup.seats.is_empty() {
        "herdr-picker-draft-help"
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
            .filter(|pane| pane.member.is_none())
            .and_then(|pane| pane.state.selection_help())
    });
    let mut notes = warning.map_or_else(Vec::new, |key| (canvas.display.wrap)(&t(key), area.w - 4));
    notes.truncate(2);
    let lower = if area.h >= 7 { 3 } else { 0 };
    let p = Panel {
        h: area.h - lower,
        ..area
    };
    let lower_panel = Panel {
        y: p.y + p.h,
        h: lower,
        ..area
    };
    let compact_draft = popup.seats.is_empty() && p.h >= 6;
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
            rows.push(Err(
                if window
                    .pane
                    .group
                    .is_some_and(|(id, _)| id == OUTSIDE_SEATS_GROUP)
                {
                    t("herdr-picker-outside-seats")
                } else if name.is_empty() {
                    t("herdr-picker-untitled-tab")
                } else {
                    name.to_owned()
                },
            ));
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
    let title = team.and_then(|seat| seat.team_name).map_or_else(
        || t(popup.header),
        |name| format!("{} {name}", t("herdr-picker-seat-team")),
    );
    canvas.panel(p, &title, &count)?;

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
        let role_width = 15;
        let seat_width = if p.w >= 92 { (p.w / 8).min(20) } else { 0 };
        let state_width = match p.w {
            76.. => 20,
            72.. => 18,
            // Leave room for window names in the narrowest Picker.
            ..=43 => 0,
            _ => 11,
        };
        let agent_width = if p.w >= 68 { 16 } else { 0 };
        let role_x = p.x + p.w - role_width - 3;
        let seat_x = role_x - seat_width;
        let state_x = seat_x - state_width;
        let agent_x = state_x - agent_width;
        let name_x = p.x + 6 + popup.panes.len().max(1).ilog10() as u16;
        for (x, label, shown) in [
            (name_x, "herdr-picker-window", true),
            (agent_x, "herdr-picker-agent", agent_width != 0),
            (state_x, "herdr-picker-state", state_width != 0),
            (seat_x, "herdr-picker-seat", seat_width != 0),
            (role_x, "herdr-picker-roles", true),
        ] {
            if !shown {
                continue;
            }
            canvas.text(x, p.y + 1, &t(label), Ink::Muted, Attribute::Bold)?;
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
            let member = pane.member;
            let changed = pane.planned_role == Some(SeatMark::Changed);
            let picked = pane.planned_role.filter(|_| !changed);
            let (marker, activity, ink) = match (pane.state, pane.activity) {
                _ if changed => ("?", "herdr-picker-seat-changed", Ink::Yellow),
                (PaneState::NoAgent, _) => ("–", "herdr-picker-no-agent", Ink::Muted),
                (PaneState::SessionChanged, _) => ("?", "herdr-picker-session-badge", Ink::Yellow),
                (PaneState::RepoUnverified, _) => ("?", "herdr-picker-repo-badge", Ink::Yellow),
                (PaneState::SharedServerDisconnected, _) => {
                    ("?", "herdr-picker-shared-server-disconnected", Ink::Yellow)
                }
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
                    Some(PickerAgent::Antigravity) => ("Antigravity CLI".to_owned(), Ink::Text),
                    None => (t("herdr-picker-activity-unknown"), Ink::Muted),
                };
                canvas.badge(agent_x, y, &agent, color)?;
            }
            if state_width != 0 {
                let mut status = format!("{marker} {}", t(activity));
                if pane.blocked_by_task {
                    let mut badge = t("herdr-picker-seat-open-badge");
                    if cells(&status) + 3 + cells(&badge) > state_width - 2 {
                        badge = t("herdr-picker-seat-open-short");
                    }
                    status = format!("{badge} · {status}");
                }
                canvas.badge(
                    state_x,
                    y,
                    &shorten(canvas.display, &status, state_width - 2),
                    ink,
                )?;
            }
            let source_seat = team.filter(|_| pane.source);
            if seat_width != 0
                && let Some(name) = pane
                    .planned_seat
                    .or(member.map(|member| member.role_id.as_str()))
                    .or(source_seat.map(|seat| seat.role))
            {
                canvas.text(
                    seat_x,
                    y,
                    &shorten(canvas.display, name, seat_width - 1),
                    Ink::Text,
                    attr,
                )?;
            }
            let (role, color) = if let Some(role) = picked {
                (t(role.label()), Ink::Yellow)
            } else if let Some(member) = member {
                role_label(member.is_coordinator, t)
            } else if source_seat.is_some() && roster.is_some() {
                role_label(popup.can_close, t)
            } else if pane.state == PaneState::NoAgent {
                (String::new(), Ink::Muted)
            } else {
                (
                    t(if popup.loading {
                        "herdr-picker-roles-loading"
                    } else if pane.state == PaneState::Seated {
                        "herdr-picker-seated-window"
                    } else if roster.is_none() && (team.is_some() || popup.pane_read_timed_out) {
                        "herdr-picker-roles-unread"
                    } else if matches!(pane.state, PaneState::Ready) {
                        "herdr-picker-unselected"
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
    if compact_draft {
        let path = Path::new(&popup.draft.path);
        let path = popup
            .directory
            .as_ref()
            .map_or(path, |directory| path.trim_prefix(directory));
        let mut summary = format!(
            "{} {} · {} {}",
            t("herdr-picker-name"),
            popup.draft.name,
            t("herdr-picker-file"),
            path.display()
        );
        if p.w < 92
            && let Some(seat) = popup
                .panes
                .get(popup.draft.focus)
                .and_then(|pane| pane.planned_seat)
        {
            summary = format!("{} {seat} · {summary}", t("herdr-picker-seat"));
        }
        canvas.line(p, p.y + p.h - 2 - note_rows as u16, &summary, Ink::Title)?;
    }
    if lower == 3 {
        use super::controls::Button;
        canvas.panel(lower_panel, &t("herdr-picker-actions"), "")?;
        let mut x = lower_panel.x + 2;
        for (button, key, enabled) in [
            (
                Button::Confirm,
                "herdr-picker-confirm",
                popup.draft.can_review && !popup.loading,
            ),
            (
                Button::Disband,
                "herdr-picker-disband",
                popup.can_close && !popup.loading,
            ),
            (Button::Close, "herdr-picker-exit", true),
        ] {
            let focused = popup.button == Some(button);
            let label = format!("{}[{}]", if focused { "❯" } else { " " }, t(key));
            let ink = if focused {
                Ink::Accent
            } else if enabled {
                Ink::Text
            } else {
                Ink::Muted
            };
            canvas.text(x, lower_panel.y + 1, &label, ink, Attribute::Bold)?;
            x += cells(&label) + 2;
        }
    }
    Ok(())
}

pub(super) fn role_key(coordinator: bool) -> &'static str {
    if coordinator {
        "herdr-picker-coordinator"
    } else {
        "herdr-picker-member"
    }
}

fn role_label(coordinator: bool, t: &impl Fn(&str) -> String) -> (String, Ink) {
    if coordinator {
        (format!("★ {}", t(role_key(true))), Ink::Title)
    } else {
        (t(role_key(false)), Ink::Accent)
    }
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
    let capacity = usize::from(list.h - 2).saturating_sub(warning.len());
    let mut start = teams.focus.min(teams.rows.len().saturating_sub(1));
    let mut used = 2;
    while start > 0 {
        let needed = 1 + usize::from(teams.rows[start - 1].group() != teams.rows[start].group());
        if used + needed > capacity {
            break;
        }
        used += needed;
        start -= 1;
    }
    let mut y = list.y + 1;
    let end = y + capacity as u16;
    for (i, team) in teams.rows.iter().enumerate().skip(start) {
        if y == end {
            break;
        }
        if i == start || team.group() != teams.rows[i - 1].group() {
            if y + 1 == end && i != start {
                break;
            }
            let heading = match team.group() {
                (Some(_), _) => team
                    .coordinator_node_name
                    .clone()
                    .unwrap_or_else(|| t("herdr-picker-teams-unnamed-node")),
                (None, true) => t("herdr-picker-own-team"),
                (None, false) => t("herdr-picker-teams-no-coordinator"),
            };
            if y + 1 < end {
                canvas.line(list, y, &heading, Ink::Title)?;
                y += 1;
            }
        }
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
        let name = team.name();
        let title = if !team.seat_only && popup.seats.iter().any(|seat| seat.run_id == team.team_id)
        {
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
        y += 1;
    }
    for (i, line) in warning.iter().enumerate() {
        let y = list.y + list.h - 1 - warning.len() as u16 + i as u16;
        canvas.line(list, y, line, Ink::Yellow)?;
    }
    if let (Some(d), Some(status)) = (detail, &teams.detail) {
        let count = (canvas.display.count)("herdr-picker-seat-count", status.seated_roles, 0);
        canvas.panel(d, status.team_name.unwrap_or(status.run_id), &count)?;
        let state_x = d.x + d.w / 2;
        let seat_width = if d.w >= 64 { d.w / 4 } else { 0 };
        let role_x = d.x + 2 + seat_width;
        if d.h >= 4 {
            let state = if status.activity_visible {
                "herdr-picker-state"
            } else {
                "herdr-picker-team-state-unavailable"
            };
            if seat_width != 0 {
                canvas.line(d, d.y + 1, &t("herdr-picker-seat"), Ink::Muted)?;
            }
            canvas.text(
                role_x,
                d.y + 1,
                &t("herdr-picker-roles"),
                Ink::Muted,
                Attribute::Reset,
            )?;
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
                let state = status.activity_visible.then(|| match member.activity {
                    MemberActivity::Stale => ("?", "herdr-picker-stale", Ink::Yellow),
                    MemberActivity::Available(activity) => activity_badge(activity),
                    MemberActivity::Unavailable => ("?", "herdr-picker-unavailable", Ink::Muted),
                });
                (member.role_id, role_label(member.is_coordinator, t), state)
            })
            .chain(status.vacant_roles.iter().map(|role| {
                (
                    role.as_str(),
                    (t("herdr-picker-unselected"), Ink::Muted),
                    Some(("○", "herdr-picker-vacant", Ink::Green)),
                )
            }));
        for (i, (seat, (role, ink), state)) in
            roles.take(usize::from(d.h.saturating_sub(3))).enumerate()
        {
            let y = d.y + 2 + i as u16;
            if seat_width != 0 {
                canvas.text(
                    d.x + 2,
                    y,
                    &shorten(canvas.display, seat, seat_width - 1),
                    Ink::Text,
                    Attribute::Reset,
                )?;
            }
            canvas.text(
                role_x,
                y,
                &shorten(canvas.display, &role, state_x - role_x - 1),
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
    use super::bundled::{IntegrationState, NodeName, WorkerState};

    let details = popup.settings;
    let config = details.and_then(|details| details.config.as_ref());
    let worker = details.and_then(|details| details.worker.as_ref());
    let unknown = || {
        t(if details.is_some() {
            "herdr-picker-settings-unavailable"
        } else {
            "herdr-picker-settings-loading"
        })
    };
    let status = |key| match key {
        Some(true) => t("herdr-picker-worker-autostart-on"),
        Some(false) => t("herdr-picker-worker-autostart-off"),
        None => unknown(),
    };
    let row = |label, value: String| format!("{}: {value}", t(label));
    let state = worker.map(|worker| {
        t(match worker.state {
            WorkerState::Ready => "herdr-picker-worker-ready",
            WorkerState::Preparing => "herdr-picker-worker-preparing",
            WorkerState::Stopped => "herdr-picker-worker-stopped",
            WorkerState::Unconfigured => "herdr-picker-settings-unset",
            WorkerState::Unavailable => "herdr-picker-settings-unavailable",
        })
    });
    let mut worker_rows = vec![
        row("herdr-picker-state", state.unwrap_or_else(unknown)),
        row(
            "herdr-picker-worker-autostart",
            status(worker.and_then(|worker| worker.login_start)),
        ),
    ];
    if p.w >= 70 && p.h >= 19 {
        let version = worker
            .and_then(|worker| worker.version.clone())
            .unwrap_or_else(unknown);
        worker_rows.push(row("herdr-picker-worker-version", version));
        if let Some(selected) = worker.and_then(|worker| worker.selected_upgrade.as_deref()) {
            worker_rows.push(row("herdr-picker-worker-restart-build", selected.into()));
        }
    }
    if p.w >= 95 && p.h >= 22 {
        let restart = match worker.and_then(|worker| worker.restart_after_failure) {
            Some(true) => t("herdr-picker-worker-restarts"),
            Some(false) => t("herdr-picker-worker-no-restart"),
            None => unknown(),
        };
        worker_rows.push(row("herdr-picker-worker-failure", restart));
    }
    let with_source = |value: String, source: Option<&str>| match source {
        Some(source) => format!("{value}  ·  {source}"),
        None => value,
    };
    let mut connection = vec![
        row(
            "herdr-picker-endpoint",
            with_source(
                config.map_or_else(unknown, |config| {
                    config
                        .endpoint
                        .clone()
                        .unwrap_or_else(|| t("herdr-picker-settings-unset"))
                }),
                config.and_then(|config| config.endpoint_source.as_deref()),
            ),
        ),
        row(
            "herdr-picker-language",
            with_source(
                t(canvas.display.language),
                config.and_then(|config| config.language_source.as_deref()),
            ),
        ),
        row(
            "herdr-picker-machine",
            match details.map(|details| &details.node) {
                Some(NodeName::Named(name)) => name.clone(),
                Some(NodeName::Unset) => t("herdr-picker-settings-unset"),
                Some(NodeName::Unavailable) | None => unknown(),
            },
        ),
    ];
    if let Some(message) = details
        .and_then(|details| details.registration)
        .and_then(Result::err)
    {
        connection.push(t(message));
    }
    if config.is_some_and(|config| config.delivery_overrides) {
        connection.push(t("herdr-picker-settings-overrides"));
    }

    let mut y = p.y;
    if p.h >= 14 {
        y += settings_panel(
            canvas,
            p,
            y,
            "herdr-picker-settings-connection",
            &t("herdr-picker-readonly"),
            &connection,
            t,
        )?;
    }
    y += settings_panel(canvas, p, y, "herdr-picker-worker", "", &worker_rows, t)?;

    let agent_status = |state, current| {
        t(match state {
            IntegrationState::Current => current,
            IntegrationState::NeedsUpdate => "herdr-picker-integration-update",
            IntegrationState::Disabled => "herdr-picker-integration-disabled",
            IntegrationState::Missing => "herdr-picker-integration-missing",
            IntegrationState::Unavailable => "herdr-picker-settings-unavailable",
        })
    };
    if p.y + p.h > y + 3 {
        let agent_rows = details
            .map(|details| {
                let mut statuses = Vec::new();
                let mut repairs = Vec::new();
                for agent in &details.agents {
                    let hooks = agent_status(agent.hooks, "herdr-picker-hook-configured");
                    let skills = agent_status(agent.skills, "herdr-picker-skill-current");
                    statuses.push(format!(
                        "{}  ·  {}: {hooks}  ·  {}: {skills}",
                        agent.name,
                        t("herdr-picker-hook"),
                        t("herdr-picker-skill"),
                    ));
                    for (step, state) in [("hooks", agent.hooks), ("skills", agent.skills)] {
                        if matches!(
                            state,
                            IntegrationState::Missing | IntegrationState::NeedsUpdate
                        ) {
                            repairs.push(format!("azami {step} install --agent {}", agent.agent));
                        }
                    }
                }
                statuses.extend(repairs);
                statuses
            })
            .filter(|rows| !rows.is_empty())
            .unwrap_or_else(|| vec![unknown()]);
        let remaining = p.y + p.h - y;
        let agent_space = remaining.saturating_sub(4).max(3).min(remaining);
        y += settings_panel(
            canvas,
            Panel {
                h: y - p.y + agent_space,
                ..p
            },
            y,
            "herdr-picker-agents",
            "",
            &agent_rows,
            t,
        )?;
    }
    if p.y + p.h > y + 3 {
        let shortcut = match popup.open_shortcuts {
            Some(keys) if !keys.is_empty() => keys.join(", "),
            Some(_) => t("herdr-picker-binding"),
            None => t("herdr-picker-shortcut-unknown"),
        };
        y += settings_panel(canvas, p, y, "herdr-picker-shortcuts", "", &[shortcut], t)?;
    }
    if y < p.y + p.h {
        canvas.line(p, y, "azami config show  ·  azami node show", Ink::Muted)?;
    }
    Ok(())
}

fn settings_panel(
    canvas: &mut Canvas<'_, impl Write>,
    parent: Panel,
    y: u16,
    title: &str,
    caption: &str,
    rows: &[String],
    t: &impl Fn(&str) -> String,
) -> io::Result<u16> {
    let available = (parent.y + parent.h).saturating_sub(y);
    let height = available.min(rows.len() as u16 + 2);
    if height < 3 {
        for (i, row) in rows.iter().take(usize::from(height)).enumerate() {
            canvas.line(parent, y + i as u16, row, Ink::Muted)?;
        }
        return Ok(height);
    }
    let panel = Panel {
        y,
        h: height,
        ..parent
    };
    canvas.panel(panel, &t(title), caption)?;
    for (i, row) in rows.iter().take(usize::from(height - 2)).enumerate() {
        canvas.line(panel, y + 1 + i as u16, row, Ink::Muted)?;
    }
    Ok(height)
}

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
            if matches!(key.code, KeyCode::Char('c' | 'C') | KeyCode::Enter) {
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

    #[test]
    fn stale_member_activity_takes_precedence_over_an_available_marker() {
        assert!(matches!(
            MemberActivity::observed("stale", true, Some("working")),
            MemberActivity::Stale
        ));
        assert!(matches!(
            MemberActivity::observed("current", false, Some("working")),
            MemberActivity::Unavailable
        ));
        assert!(matches!(
            MemberActivity::observed("current", true, Some("working")),
            MemberActivity::Available(Activity::Working)
        ));
    }

    use super::*;

    fn pane<'a>(name: &'a str, group: Option<(&'a str, &'a str)>) -> Pane<'a> {
        Pane {
            member: None,
            label: name,
            state: PaneState::Ready,
            activity: Activity::Idle,
            agent: None,
            group,
            source: false,
            visible: true,
            blocked_by_task: false,
            planned_role: None,
            planned_seat: None,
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
                rows: &[],
                focus: 0,
                has_more: false,
                detail: None,
                loaded: false,
                loading: false,
            },
            settings: None,
            draft: Draft {
                focus: 0,
                path: "",
                name: "",
                can_pick: false,
                can_review: false,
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
            button: None,
            message: None,
            pane_message: None,
            pane_read_timed_out: false,
            open_shortcuts: None,
            directory: None,
        }
    }

    fn test_display() -> Display<'static> {
        Display {
            label: &str::to_owned,
            count: &|_, count, _| count.to_string(),
            language: "",
            colors: 0,
            logo: &|_, _| Vec::new(),
            clip: |text, width| text.chars().take(usize::from(width)).collect(),
            plain: str::to_owned,
            wrap: |text, _| vec![text.to_owned()],
        }
    }

    fn panel_frame(
        size: (u16, u16),
        draw_panel: impl FnOnce(&mut Canvas<'_, Vec<u8>>, Panel) -> io::Result<()>,
    ) -> String {
        let display = test_display();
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
    fn settings_identifies_worker_and_configuration_guidance() {
        let view = empty_view();
        for width in [140, 100, 80] {
            let frame = panel_frame((width, 26), |canvas, panel| {
                settings(canvas, panel, &view, &str::to_owned)
            });
            assert!(
                frame.contains("herdr-picker-worker-autostart"),
                "{width}: {frame}"
            );
            assert!(frame.contains("azami node show"), "{width}: {frame}");
        }
    }

    #[test]
    fn settings_shows_worker_states_and_selected_build() {
        use super::super::bundled::{Settings, SettingsDetails, WorkerSettings, WorkerState};

        let render = |details: &SettingsDetails, width| {
            let mut view = empty_view();
            view.settings = Some(details);
            panel_frame((width, 30), |canvas, panel| {
                settings(canvas, panel, &view, &str::to_owned)
            })
        };
        let mut details = SettingsDetails {
            config: Some(Settings {
                endpoint: Some("https://example.net".into()),
                ..Settings::default()
            }),
            worker: Some(WorkerSettings {
                state: WorkerState::Ready,
                login_start: Some(true),
                restart_after_failure: Some(false),
                version: Some("0.0.3-dev (abcd1234)".into()),
                selected_upgrade: Some("0.0.3-dev (abcd1235)".into()),
            }),
            ..SettingsDetails::default()
        };
        let full = render(&details, 140);
        for expected in [
            "herdr-picker-worker-ready",
            "herdr-picker-worker-autostart-on",
            "abcd1234",
            "abcd1235",
            "herdr-picker-worker-no-restart",
        ] {
            assert!(full.contains(expected), "{full}");
        }
        assert!(!full.contains("azami node add"));
        for language in ["en", "ja"] {
            let guidance = crate::picker::catalog_source(language)
                .lines()
                .find_map(|line| line.strip_prefix("herdr-picker-worker-no-restart = "))
                .unwrap();
            assert!(guidance.contains("azami worker restart"));
        }
        let compact = render(&details, 80);
        assert!(compact.contains("abcd1235"));
        assert!(!compact.contains("herdr-picker-worker-no-restart"));

        let worker = details.worker.as_mut().unwrap();
        worker.state = WorkerState::Stopped;
        worker.login_start = Some(false);
        worker.selected_upgrade = None;
        let stopped = render(&details, 100);
        assert!(stopped.contains("herdr-picker-worker-stopped"));
        assert!(stopped.contains("herdr-picker-worker-autostart-off"));
        assert!(!stopped.contains("azami node add https://example.net"));
        assert!(!stopped.contains("abcd1235"));

        details.worker = None;
        let unreadable = render(&details, 80);
        assert!(unreadable.contains("herdr-picker-settings-unavailable"));
        assert!(unreadable.contains("herdr-picker-worker-autostart"));
        assert!(!unreadable.contains("herdr-picker-worker-stopped"));
    }

    #[test]
    fn settings_distinguishes_unset_node_name_from_unavailable() {
        use super::super::bundled::{NodeName, SettingsDetails};

        let render = |details: &SettingsDetails| {
            let mut view = empty_view();
            view.settings = Some(details);
            panel_frame((100, 30), |canvas, panel| {
                settings(canvas, panel, &view, &str::to_owned)
            })
        };
        let mut details = SettingsDetails {
            node: NodeName::Unset,
            ..SettingsDetails::default()
        };
        assert!(render(&details).contains("herdr-picker-machine: herdr-picker-settings-unset"));
        details.node = NodeName::Unavailable;
        assert!(
            render(&details).contains("herdr-picker-machine: herdr-picker-settings-unavailable")
        );
        details.node = NodeName::Named("Example workstation".into());
        assert!(render(&details).contains("herdr-picker-machine: Example workstation"));
    }

    #[test]
    fn member_team_heading_does_not_claim_no_coordinator() {
        let mut popup = empty_view();
        popup.seats = vec![Seat {
            run_id: "own",
            member_id: "member",
            role: "reviewer",
            team_name: Some("Own"),
        }];
        let rows = [TeamRow {
            team_id: "own".into(),
            team_name: Some("Own".into()),
            coordinator_node_id: None,
            coordinator_node_name: None,
            seat_only: true,
        }];
        popup.teams.rows = &rows;
        let frame = panel_frame((100, 26), |canvas, panel| {
            teams(canvas, panel, &popup, &str::to_owned)
        });
        assert!(
            !frame.contains("herdr-picker-teams-no-coordinator"),
            "{frame:?}"
        );
    }

    #[test]
    fn settings_distinguishes_unset_endpoint_and_ignores_seat_name() {
        use super::super::bundled::{NodeName, Settings, SettingsDetails};

        let details = SettingsDetails {
            config: Some(Settings::default()),
            node: NodeName::Unavailable,
            ..SettingsDetails::default()
        };
        let mut view = empty_view();
        view.settings = Some(&details);
        let frame = panel_frame((100, 30), |canvas, panel| {
            settings(canvas, panel, &view, &str::to_owned)
        });
        assert!(
            frame.contains("herdr-picker-endpoint: herdr-picker-settings-unset"),
            "{frame:?}"
        );
        assert!(
            frame.contains("herdr-picker-machine: herdr-picker-settings-unavailable"),
            "{frame:?}"
        );
        assert!(!frame.contains("Previous machine"), "{frame:?}");
    }

    #[test]
    fn teams_draws_a_heading_even_for_one_group() {
        let mut popup = empty_view();
        let rows = [TeamRow {
            team_id: "team".into(),
            team_name: Some("local-team".into()),
            coordinator_node_id: None,
            coordinator_node_name: None,
            ..TeamRow::default()
        }];
        popup.teams.rows = &rows;
        let frame = panel_frame((80, 18), |canvas, panel| {
            teams(canvas, panel, &popup, &|key| {
                match key {
                    "herdr-picker-teams-no-coordinator" => "No coordinator",
                    _ => "",
                }
                .to_owned()
            })
        });
        assert!(frame.contains("No coordinator"), "{frame:?}");
        assert!(frame.contains("local-team"), "{frame:?}");
    }

    #[test]
    fn picker_keeps_window_names_at_forty_columns() {
        let mut popup = empty_view();
        popup.panes = vec![pane("Build shell", None), pane("Review", None)];
        let label = |key: &str| {
            crate::picker::catalog_source("en")
                .lines()
                .filter_map(|line| line.split_once(" = "))
                .find_map(|(name, value)| (name == key).then_some(value))
                .unwrap_or_default()
                .to_owned()
        };
        let display = Display {
            label: &label,
            ..test_display()
        };
        let frame = |width| {
            let mut output = Vec::new();
            draw(&mut output, &popup, width, 18, &display).unwrap();
            String::from_utf8(output).unwrap()
        };
        let wide = frame(80);
        assert!(wide.contains("Status") && wide.contains("Role"));
        assert!(wide.contains("Build shell") && wide.contains("Review"));

        let narrow = frame(40);
        assert!(
            narrow.contains("Build shell") && narrow.contains("Review"),
            "a 40-column Picker must show window names"
        );
        assert!(narrow.contains("Role") && narrow.contains("Unselected"));
        assert!(!narrow.contains("Status"));
    }

    #[test]
    fn team_detail_shows_the_current_name_and_marks_retained_activity_stale() {
        let mut popup = empty_view();
        let rows = [TeamRow {
            team_id: "team".into(),
            team_name: Some("Prior name".into()),
            ..TeamRow::default()
        }];
        popup.teams.rows = &rows;
        popup.teams.detail = Some(Team {
            run_id: "team",
            team_name: Some("Current name"),
            seated_roles: 1,
            activity_visible: true,
            members: Some(vec![Member {
                member_id: "member",
                role_id: "review",
                is_coordinator: false,
                seat: None,
                activity: MemberActivity::Stale,
            }]),
            vacant_roles: &[],
        });
        let frame = panel_frame((112, 24), |canvas, panel| {
            teams(canvas, panel, &popup, &|key| {
                if key == "herdr-picker-stale" {
                    "Stale".to_owned()
                } else {
                    String::new()
                }
            })
        });
        for expected in ["Prior name", "Current name", "review", "Stale"] {
            assert!(frame.contains(expected), "{frame:?}");
        }
    }

    #[test]
    fn a_narrow_review_shows_its_whole_notice_and_every_seat() {
        const NOTICE: &str = "herdr picker create unchecked";
        let mut popup = empty_view();
        popup.message = Some(NOTICE);
        popup.review.render = &|_, _| {
            Some(ReviewBody {
                lines: vec!["name".into(), "lead".into(), "builder".into()],
                help: String::new(),
                first_heading: None,
            })
        };
        let display = Display {
            wrap: |text, _| text.split(' ').map(str::to_owned).collect(),
            ..test_display()
        };
        let mut output = Vec::new();
        draw(&mut output, &popup, 40, 15, &display).unwrap();
        let frame = String::from_utf8(output).unwrap();
        for expected in NOTICE.split(' ').chain(["lead", "builder"]) {
            assert!(frame.contains(expected), "{expected}: {frame:?}");
        }
    }

    #[test]
    fn narrow_review_lists_each_change_once() {
        use crate::picker::modal::{Modal, Text};

        let mut popup = empty_view();
        popup.panes = vec![
            pane("Same window name", Some(("east", "East"))),
            pane("Same window name", Some(("west", "West"))),
        ];
        let list = panel_frame((40, 12), |canvas, area| {
            picker(canvas, area, &popup, &str::to_owned)
        });
        let modal = Modal::Add {
            rows: vec![
                "Same window name (p1) → reviewer".into(),
                "Same window name (p2) → verifier".into(),
            ],
            failure_message: None,
            next_commands: Vec::new(),
            notice: None,
            help: "herdr-picker-add-review-help",
        };
        let (rows, _) = modal.render(
            &Text {
                label: &str::to_owned,
                wrap: |text, _| vec![text.into()],
            },
            10,
            32,
            0,
        );
        for index in 0..2 {
            let reference = window_reference(index);
            assert!(list.contains(&reference), "{list}");
        }
        assert!(list.contains("East") && list.contains("West"), "{list:?}");
        assert_eq!(rows.len(), 3);
    }

    #[test]
    fn completed_turn_has_its_own_activity_badge() {
        let (marker, label, _) = activity_badge(Activity::observed(Some("done")));
        assert_eq!((marker, label), ("✓", "herdr-picker-activity-done"));
        let (marker, label, _) = activity_badge(Activity::observed(Some("idle")));
        assert_eq!((marker, label), ("○", "herdr-picker-activity-idle"));
        let (marker, label, _) = activity_badge(Activity::observed(Some("quota_exhausted")));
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
            panel_frame((76, height), |canvas, panel| {
                picker(canvas, panel, popup, &str::to_owned)
            })
        };

        let full = frame(&popup, 13);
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
        let same_tab = frame(&popup, 12);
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
    fn picker_keeps_seat_names_out_of_roles_at_both_widths() {
        let reviewer = super::super::bundled::Member {
            role_id: "reviewer".into(),
            ..Default::default()
        };
        let mut popup = empty_view();
        popup.panes = vec![
            pane("source", None),
            pane("other", None),
            pane("free", None),
        ];
        popup.panes[0].source = true;
        popup.panes[1].member = Some(&reviewer);
        popup.can_close = true;
        popup.seats.push(Seat {
            run_id: "team",
            member_id: "lead",
            role: "lead",
            team_name: None,
        });
        popup.team = Some(Team {
            run_id: "team",
            team_name: None,
            seated_roles: 2,
            activity_visible: true,
            members: Some(vec![Member {
                role_id: "reviewer",
                member_id: "member-2",
                is_coordinator: false,
                seat: Some(MemberPlace {
                    node_display_name: None,
                }),
                activity: MemberActivity::Available(Activity::Idle),
            }]),
            vacant_roles: &[],
        });
        let copy = |key: &str| {
            crate::picker::catalog_source("en")
                .lines()
                .filter_map(|line| line.split_once(" = "))
                .find_map(|(name, value)| (name == key).then_some(value))
                .unwrap_or("")
                .to_owned()
        };
        for (width, show_seats) in [(100, true), (80, false)] {
            let frame = panel_frame((width - 4, 18), |canvas, area| {
                picker(canvas, area, &popup, &copy)
            });
            assert!(frame.contains("★ Coordinator"), "{frame:?}");
            assert!(
                frame.contains("Member") && frame.contains("Unselected"),
                "{frame:?}"
            );
            assert!(!frame.contains("★ lead"), "{frame:?}");
            assert_eq!(frame.contains("reviewer"), show_seats, "{frame:?}");
        }
    }

    #[test]
    fn japanese_picker_uses_one_name_for_coordinator() {
        let catalog = crate::picker::catalog_source("ja");
        assert!(catalog.contains("herdr-picker-coordinator = 司令塔"));
        assert!(!catalog.contains("コーディネーター"));
    }

    #[test]
    fn occupied_window_shows_its_seated_status_and_coordinator_guidance() {
        let mut popup = empty_view();
        popup.panes.push(Pane {
            state: PaneState::Seated,
            ..pane("Reviewer", None)
        });
        for (language, status, guidance) in [
            ("en", "Already seated", "Team coordinator’s window"),
            ("ja", "着席済み", "司令塔の窓からピッカーを開いてください"),
        ] {
            let catalog = crate::picker::catalog_source(language);
            let frame = panel_frame((120, 18), |canvas, panel| {
                picker(canvas, panel, &popup, &|key| {
                    catalog
                        .lines()
                        .filter_map(|line| line.split_once(" = "))
                        .find_map(|(name, value)| (name == key).then_some(value))
                        .unwrap_or_default()
                        .to_owned()
                })
            });
            assert!(
                frame.contains(status) && frame.contains(guidance),
                "{frame}"
            );
        }
    }

    #[test]
    fn ready_is_shown_only_when_the_role_keys_are_enabled() {
        let mut popup = empty_view();
        popup.panes.push(pane("candidate", None));
        popup.team = Some(Team {
            run_id: "team",
            team_name: None,
            seated_roles: 1,
            activity_visible: true,
            members: Some(Vec::new()),
            vacant_roles: &[],
        });
        popup.seats.push(Seat {
            run_id: "team",
            member_id: "lead",
            role: "lead",
            team_name: None,
        });
        for (loading, expected) in [(true, "Loading"), (false, "Ready")] {
            popup.loading = loading;
            let frame = panel_frame((100, 18), |canvas, panel| {
                picker(canvas, panel, &popup, &|key| {
                    match key {
                        "herdr-picker-roles-loading" => "Loading",
                        "herdr-picker-unselected" => "Ready",
                        _ => "",
                    }
                    .to_owned()
                })
            });
            assert!(frame.contains(expected), "{frame}");
            assert_eq!(frame.contains("Ready"), !loading, "{frame}");
        }
    }
}
