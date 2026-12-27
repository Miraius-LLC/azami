//! Review, progress and outcome views for the Picker.

use super::controls::{Edit, Editing};

pub struct CloseReview<'a> {
    pub name: &'a str,
    pub seats: u64,
    pub ready: bool,
    pub open_members: usize,
    pub open_tasks: u64,
    pub tasks: Vec<OpenTask<'a>>,
    pub unresolved_input: bool,
    pub input_member: Option<String>,
    pub seats_changed: bool,
}

pub struct OpenTask<'a> {
    pub member: String,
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
    Unknown,
}

pub enum Modal<'a> {
    Close(Close<'a>),
    Created {
        name: &'a str,
        status: Option<&'a str>,
    },
    Unknown(String),
    Edit(&'a Editing),
    Added(Option<&'a str>),
    Add {
        rows: Vec<String>,
        failure_message: Option<String>,
        next_commands: Vec<String>,
        notice: Option<String>,
        help: &'static str,
    },
    Create {
        name: &'a str,
        rows: Vec<String>,
        notice: String,
        enrolled: bool,
    },
}

pub struct Text<'a> {
    pub label: &'a dyn Fn(&str) -> String,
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
            Self::Close(state) => state.render(text, height, width, scroll),
            Self::Created { name, status } => (
                [
                    t("herdr-picker-created"),
                    format!("{}  {name}", t("herdr-picker-name")),
                ]
                .into_iter()
                .chain(status.map(|status| {
                    t(notice_status(
                        Some(status),
                        "herdr-picker-created-notice-status",
                    ))
                }))
                .collect(),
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
                std::iter::once(t("herdr-picker-add-committed"))
                    .chain(status.map(|status| {
                        t(notice_status(Some(status), "herdr-picker-notice-pending"))
                    }))
                    .collect(),
                t(if status.is_some() {
                    "herdr-picker-notice-result-help"
                } else {
                    "herdr-picker-tabs-help"
                }),
            ),
            Self::Add {
                rows,
                failure_message,
                next_commands,
                notice,
                help,
            } => {
                let mut lines = vec![t("herdr-picker-add-review")];
                lines.extend(rows);
                lines.extend(notice);
                lines.extend(failure_message);
                lines.extend(next_commands);
                (review_window(lines, scroll, height), t(help))
            }
            Self::Create {
                name,
                rows,
                notice,
                enrolled,
            } => {
                let mut lines = vec![
                    t("herdr-picker-review"),
                    format!("{}  {name}", t("herdr-picker-name")),
                ];
                lines.extend(rows);
                lines.push(notice);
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
                    if review.unresolved_input {
                        lines.push(t("herdr-picker-close-input"));
                        lines.extend(review.input_member);
                    } else if review.open_tasks == 0 && !review.seats_changed {
                        lines.push(t("herdr-picker-close-blocked"));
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
                    lines.push(format!("{}  {summary}  ·  {state}", task.member));
                }
                if review.seats_changed {
                    lines.push(t("herdr-picker-close-seats-changed"));
                }
                controls
            }
            Self::Unavailable => {
                lines.push(t("herdr-picker-close-unavailable"));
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
                "herdr-picker-close-refresh-help"
            }
            Self::Unknown => {
                lines.push(t("herdr-picker-close-unknown"));
                "herdr-picker-close-lookup-help"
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

fn notice_status(status: Option<&str>, unconfirmed: &'static str) -> &'static str {
    match status {
        Some("received" | "turn_started") => "herdr-picker-notice-received",
        Some("pending" | "awaiting_first_turn") => "herdr-picker-created-notice-queued",
        Some("unknown" | "input_unknown") | None => unconfirmed,
        _ => "herdr-picker-notice-unavailable",
    }
}

fn review_window(lines: Vec<String>, scroll: usize, height: usize) -> Vec<String> {
    let offset = scroll.min(lines.len().saturating_sub(height));
    lines.into_iter().skip(offset).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn english(key: &str) -> String {
        include_str!("../../locales/en.ftl")
            .lines()
            .filter_map(|line| line.split_once(" = "))
            .find_map(|(name, value)| (name == key).then_some(value))
            .unwrap_or(key)
            .to_owned()
    }

    #[test]
    fn formation_modals_show_notice_status_in_both_languages() {
        let mut frames = Vec::new();
        for (language, catalog) in [
            ("en", include_str!("../../locales/en.ftl")),
            ("ja", include_str!("../../locales/ja.ftl")),
        ] {
            let label = |key: &str| {
                catalog
                    .lines()
                    .filter_map(|line| line.split_once(" = "))
                    .find_map(|(name, value)| (name == key).then_some(value))
                    .unwrap_or(key)
                    .to_owned()
            };
            let text = Text {
                label: &label,
                wrap: |line, _| vec![line.to_owned()],
            };
            let render = |status| {
                Modal::Created {
                    name: "shell-first-input",
                    status,
                }
                .render(&text, 20, 100, 0)
            };
            let (lines, help) = render(Some("pending"));
            println!("{language} team-created:\n{}\n{help}", lines.join("\n"));
            for status in ["pending", "awaiting_first_turn"] {
                let created = render(Some(status)).0;
                let added = Modal::Added(Some(status)).render(&text, 20, 100, 0).0;
                let queued = label("herdr-picker-created-notice-queued");
                assert!(created.contains(&queued), "{language}: {created:?}");
                assert!(added.contains(&queued), "{language}: {added:?}");
            }
            for status in ["unknown", "input_unknown"] {
                let created = render(Some(status)).0;
                let added = Modal::Added(Some(status)).render(&text, 20, 100, 0).0;
                assert_eq!(
                    created.last(),
                    Some(&label("herdr-picker-created-notice-status"))
                );
                assert_eq!(added.last(), Some(&label("herdr-picker-notice-pending")));
            }
            frames.push((
                lines,
                render(Some("expired")).0,
                label("herdr-picker-notice-unavailable"),
            ));
        }
        for (lines, failed, unavailable) in frames {
            assert!(lines.iter().any(|line| line.contains("shell-first-input")));
            assert!(
                !lines.iter().any(|line| line.contains("run:start-")),
                "{lines:?}"
            );
            assert!(
                lines.iter().any(|line| line.contains("azami message list")),
                "{lines:?}"
            );
            assert!(failed.contains(&unavailable), "{failed:?}");
        }
    }

    #[test]
    fn adjustment_without_a_formation_notice_does_not_show_delivery() {
        let text = Text {
            label: &english,
            wrap: |line, _| vec![line.to_owned()],
        };
        let (lines, help) = Modal::Added(None).render(&text, 20, 80, 0);
        assert_eq!(lines, ["Seat changes applied."]);
        assert!(!help.contains("Message"), "{help}");
    }

    #[test]
    fn unknown_closure_offers_an_in_place_lookup() {
        let text = Text {
            label: &english,
            wrap: |line, _| vec![line.to_owned()],
        };
        let (lines, help) = Modal::Close(Close::Unknown).render(&text, 20, 80, 0);
        assert!(help.contains('↵'), "{help}");
        assert!(lines.iter().all(|line| !line.contains("command-id")));
    }
}
