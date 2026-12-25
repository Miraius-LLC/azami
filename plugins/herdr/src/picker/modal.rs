//! Review, progress and outcome views for the Picker.

use super::{
    controls::{Edit, Editing},
    terminal::window_reference,
};

pub struct CloseReview<'a> {
    pub name: &'a str,
    pub seats: u64,
    pub ready: bool,
    pub open_members: usize,
    pub open_tasks: u64,
    pub tasks: Vec<OpenTask<'a>>,
    pub unresolved_input: Option<&'a str>,
    pub seats_changed: bool,
}

pub struct OpenTask<'a> {
    pub role: &'a str,
    pub summary: Option<&'a str>,
    pub has_result: bool,
}

pub enum Close<'a> {
    Review(CloseReview<'a>),
    Unavailable,
    Finished {
        reported: Option<bool>,
        pending: &'a [String],
        no_window: &'a [String],
        capacity: &'a [String],
    },
    Refused(&'a str),
    Unknown(&'a str),
}

pub struct ReviewedRole<'a> {
    pub role: &'a str,
    pub placement: Option<Placement<'a>>,
}

pub struct Placement<'a> {
    pub node: &'a str,
    pub pane: &'a str,
    pub label: &'a str,
    pub row: Option<usize>,
}

pub enum Modal<'a> {
    Close {
        state: Close<'a>,
        command: Option<String>,
    },
    Created {
        name: &'a str,
        id: &'a str,
        status: Option<&'a str>,
    },
    Unknown(String),
    Edit(&'a Editing),
    Added(Option<&'a str>),
    Add {
        adjustments: Vec<String>,
        seats: Vec<(&'a str, Placement<'a>)>,
        failure_message: Option<String>,
        next_commands: Vec<String>,
        preview: Option<String>,
        attempted: bool,
        stopped: bool,
    },
    Create {
        name: &'a str,
        roles: Vec<ReviewedRole<'a>>,
        preview: Option<String>,
        enrolled: bool,
    },
}

pub struct Text<'a> {
    pub label: &'a dyn Fn(&str) -> String,
    pub plain: fn(&str) -> String,
    pub wrap: fn(&str, u16) -> Vec<String>,
}

pub fn fits(
    width: u16,
    height: u16,
    addition_rows: Option<usize>,
    create_rows: Option<usize>,
    close_name: Option<&str>,
    text: &Text<'_>,
) -> bool {
    const MIN_REVIEW_WIDTH: u16 = 40;
    let body = usize::from(height.saturating_sub(10));
    addition_rows.is_none_or(|rows| width >= MIN_REVIEW_WIDTH && rows + 2 <= body)
        && create_rows
            .is_none_or(|rows| width >= MIN_REVIEW_WIDTH && rows <= body.saturating_sub(2))
        && close_name.is_none_or(|name| {
            width >= MIN_REVIEW_WIDTH
                && body >= 9
                && close_heading(name, text, width - 8).len() < body
        })
}

fn close_heading(name: &str, text: &Text<'_>, width: u16) -> Vec<String> {
    (text.wrap)(
        &format!("{}  {name}", (text.label)("herdr-picker-name")),
        width,
    )
}

impl Modal<'_> {
    pub fn render(
        self,
        text: &Text<'_>,
        height: usize,
        width: u16,
        scroll: usize,
    ) -> (Vec<String>, String) {
        let t = text.label;
        match self {
            Self::Close { state, command } => state.render(text, height, width, scroll, command),
            Self::Created { name, id, status } => (
                vec![
                    t("herdr-picker-created"),
                    format!("{}  {name}", t("herdr-picker-name")),
                    t("herdr-picker-team-id"),
                    id.into(),
                    t(notice_status(status)),
                ],
                t("herdr-picker-notice-result-help"),
            ),
            Self::Unknown(id) => (
                vec![
                    t("herdr-picker-unknown"),
                    t("herdr-picker-team-id"),
                    id,
                    t("herdr-picker-unknown-next"),
                ],
                t("herdr-picker-unknown-help"),
            ),
            Self::Edit(edit) => {
                let field = match edit.field {
                    Edit::File => "herdr-picker-file",
                    Edit::Name => "herdr-picker-name",
                };
                (
                    vec![t(field), format!("› {}▏", edit.value)],
                    t(if matches!(edit.field, Edit::File) {
                        "herdr-picker-file-help"
                    } else {
                        "herdr-picker-edit-help"
                    }),
                )
            }
            Self::Added(status) => (
                vec![t("herdr-picker-add-committed"), t(notice_status(status))],
                t("herdr-picker-notice-result-help"),
            ),
            Self::Add {
                adjustments,
                seats,
                failure_message,
                next_commands,
                preview,
                attempted,
                stopped,
            } => {
                let mut lines = vec![t("herdr-picker-add-review")];
                for (role, pane) in seats {
                    lines.push(seat_line(role, &pane));
                    lines.push(pane_identity(pane, text.plain));
                }
                lines.extend(adjustments);
                lines.extend(failure_message);
                lines.extend(next_commands);
                append_preview(&mut lines, preview, text, width);
                (
                    review_window(lines, scroll, height),
                    t(if stopped {
                        "herdr-picker-adjust-refresh-help"
                    } else if attempted {
                        "herdr-picker-add-retry-help"
                    } else {
                        "herdr-picker-add-review-help"
                    }),
                )
            }
            Self::Create {
                name,
                roles,
                preview,
                enrolled,
            } => {
                let mut lines = vec![
                    t("herdr-picker-review"),
                    format!("{}  {name}", t("herdr-picker-name")),
                ];
                for ReviewedRole { role, placement } in roles {
                    let Some(placement) = placement else {
                        lines.push(format!("{role} — {}", t("herdr-picker-review-unseated")));
                        continue;
                    };
                    lines.push(seat_line(role, &placement));
                    lines.push(pane_identity(placement, text.plain));
                }
                append_preview(&mut lines, preview, text, width);
                (
                    review_window(lines, scroll, height),
                    t(if enrolled {
                        "herdr-picker-review-create-help"
                    } else {
                        "herdr-picker-review-help"
                    }),
                )
            }
        }
    }
}

impl Close<'_> {
    fn render(
        self,
        text: &Text<'_>,
        height: usize,
        width: u16,
        scroll: usize,
        command: Option<String>,
    ) -> (Vec<String>, String) {
        let t = text.label;
        let mut heading = Vec::new();
        let mut lines = Vec::new();
        let controls = match self {
            Self::Review(review) => {
                heading = close_heading(review.name, text, width);
                lines.push(format!(
                    "{}  {}",
                    t("herdr-picker-close-seats"),
                    review.seats
                ));
                let controls = if review.ready {
                    lines.push(format!("{}  0", t("herdr-picker-close-open-tasks")));
                    lines.push(String::new());
                    lines.push(t("herdr-picker-close-keeps-windows"));
                    lines.push(t("herdr-picker-close-announce"));
                    "herdr-picker-close-confirm-help"
                } else {
                    lines.push(format!(
                        "{}  {}",
                        t("herdr-picker-close-open-members"),
                        review.open_members
                    ));
                    lines.push(format!(
                        "{}  {}",
                        t("herdr-picker-close-open-tasks"),
                        review.open_tasks
                    ));
                    if let Some(delivery) = review.unresolved_input {
                        lines.push(t("herdr-picker-close-input"));
                        lines.push(delivery.into());
                    } else if review.open_tasks == 0 && !review.seats_changed {
                        lines.push(t("herdr-picker-close-blocked"));
                    }
                    lines.extend(command);
                    if review.open_tasks != 0 {
                        lines.push(t("herdr-picker-close-cancel-task"));
                    }
                    lines.push(t("herdr-picker-close-keeps-windows"));
                    "herdr-picker-close-refresh-help"
                };
                if review.open_tasks > review.tasks.len() as u64 {
                    lines.push(t("herdr-picker-close-task-unavailable"));
                }
                for task in review.tasks {
                    let state = t(if task.has_result {
                        "herdr-picker-close-result-open"
                    } else {
                        "herdr-picker-close-task-open"
                    });
                    let summary = task
                        .summary
                        .map_or_else(|| t("herdr-picker-close-task-unavailable"), str::to_owned);
                    lines.push(format!("{}  {summary}  ·  {state}", task.role));
                }
                if review.seats_changed {
                    lines.push(t("herdr-picker-close-seats-changed"));
                }
                controls
            }
            Self::Unavailable => {
                lines.push(t("herdr-picker-close-unavailable"));
                lines.extend(command);
                "herdr-picker-close-refresh-help"
            }
            Self::Finished {
                reported,
                pending,
                no_window,
                capacity,
            } => {
                lines.push(t("herdr-picker-close-finished"));
                lines.push(t("herdr-picker-close-keeps-windows"));
                if reported == Some(false) {
                    lines.push(t("cli-team-close-notice-replayed"));
                } else if reported.is_none() {
                    lines.push(t("cli-team-close-notice-unsupported"));
                } else {
                    for (key, roles) in [
                        ("cli-team-close-unconfirmed", pending),
                        ("cli-team-close-no-window", no_window),
                        ("cli-team-close-capacity", capacity),
                    ] {
                        if !roles.is_empty() {
                            lines.push(t(key));
                            lines.extend(roles.iter().cloned());
                        }
                    }
                }
                "herdr-picker-close-back-help"
            }
            Self::Refused(reason) => {
                lines.push(t("herdr-picker-close-refused"));
                lines.push(reason.into());
                lines.extend(command);
                "herdr-picker-close-refresh-help"
            }
            Self::Unknown(command) => {
                lines.push(t("herdr-picker-close-unknown"));
                lines.push(command.into());
                "herdr-picker-close-back-help"
            }
        };
        let lines = lines
            .into_iter()
            .flat_map(|line| (text.wrap)(&line, width))
            .collect();
        let scroll_height = height.saturating_sub(heading.len());
        heading.extend(review_window(lines, scroll, scroll_height));
        (heading, t(controls))
    }
}

fn pane_identity(placement: Placement<'_>, plain: fn(&str) -> String) -> String {
    let compact = |id| {
        let id = plain(id);
        if id.chars().count() <= 14 {
            return id;
        }
        let prefix: String = id.chars().take(4).collect();
        let mut tail: Vec<_> = id.chars().rev().take(8).collect();
        tail.reverse();
        format!("{prefix}…{}", tail.into_iter().collect::<String>())
    };
    format!(
        "    {} / {}",
        compact(placement.node),
        compact(placement.pane)
    )
}

fn seat_line(role: &str, placement: &Placement<'_>) -> String {
    let label = if placement.label.is_empty() {
        "—"
    } else {
        placement.label
    };
    match placement.row {
        Some(index) => format!("{}  {role}  →  {label}", window_reference(index)),
        None => format!("{role}  →  {label}"),
    }
}

fn notice_status(status: Option<&str>) -> &'static str {
    match status {
        Some("received" | "turn_started") => "herdr-picker-notice-received",
        Some("pending" | "unknown" | "input_unknown") | None => "herdr-picker-notice-pending",
        _ => "herdr-picker-notice-unavailable",
    }
}

fn append_preview(lines: &mut Vec<String>, rendered: Option<String>, text: &Text<'_>, width: u16) {
    if let Some(rendered) = rendered {
        lines.push(String::new());
        lines.push((text.label)("herdr-picker-notice-preview"));
        lines.extend(rendered.lines().flat_map(|line| (text.wrap)(line, width)));
    }
}

fn review_window(lines: Vec<String>, scroll: usize, height: usize) -> Vec<String> {
    let offset = scroll.min(lines.len().saturating_sub(height));
    lines.into_iter().skip(offset).collect()
}
