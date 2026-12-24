use std::io::{self, IsTerminal as _, Write};

use azami_cli::Language;
use azami_i18n::{Catalog, MessageValue};
use azami_message::formation as notice;
use azami_plugin_herdr::picker::{Activity, terminal as view};
use crossterm::event::KeyCode;

use super::{Closure, Edit, Outcome, Popup, Tab, label};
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
    let mut session = Session {
        popup,
        catalog,
        language,
        style: Style::detect(io::stdout().is_terminal(), Background::Terminal),
    };
    view::run(screen.output(), &mut session).await
}

struct Session<'a> {
    popup: &'a mut Popup,
    catalog: &'a Catalog,
    language: Language,
    style: Style,
}

impl view::Session for Session<'_> {
    fn draw(&self, output: &mut impl Write, width: u16, height: u16) -> io::Result<()> {
        draw(
            output,
            self.popup,
            self.catalog,
            self.language,
            width,
            height,
            self.style,
        )
    }

    fn loading(&self) -> bool {
        self.popup.pane_load.is_some() || self.popup.team_load.is_some()
    }

    async fn apply_read(&mut self) {
        tokio::select! {
            update = poll_panes(&mut self.popup.pane_load) => self.popup.update_panes(update),
            read = poll_read(&mut self.popup.team_load) => self.popup.finish_teams(read),
        }
    }

    fn confirm_fits(&self, width: u16, height: u16) -> bool {
        review_fits(self.popup, self.catalog, width, height)
    }

    async fn key(&mut self, key: KeyCode) -> bool {
        self.popup.key(key).await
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

fn review_fits(popup: &Popup, catalog: &Catalog, width: u16, height: u16) -> bool {
    const MIN_REVIEW_WIDTH: u16 = 40;
    popup.tab != Tab::Picker
        || (popup.addition.as_ref().is_none_or(|addition| {
            width >= MIN_REVIEW_WIDTH && addition.rows.len() + 2 <= body_height(height)
        }) && popup.review.as_ref().is_none_or(|intent| {
            width >= MIN_REVIEW_WIDTH
                && intent.formation.roles.len() + intent.seats.len()
                    <= body_height(height).saturating_sub(2)
        }) && popup.closure.as_ref().is_none_or(|closure| {
            let Closure::Review(review) = closure else {
                return true;
            };
            !review.can_close()
                || (width >= MIN_REVIEW_WIDTH
                    && body_height(height) >= 9
                    && closure_team_heading(review, &|key| label(catalog, key), width - 8).len()
                        < body_height(height))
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
    let render_review = |height, width| review(popup, &t, height, width);
    let current = popup.team.as_ref();
    let focused = popup.panes.get(popup.draft.focus);
    let node = (popup.tab == Tab::Settings).then(|| popup.node_client());
    let settings = popup.settings.as_ref().ok();
    let formation = popup.draft.formation.as_ref();
    let planned_role = |pane: &super::Pane| {
        let binding = pane.binding.as_ref()?;
        current.and_then(|team| team.selected(binding)).or_else(|| {
            let choice = popup.draft.choice(binding)?;
            Some(formation?.roles.get(choice)?.id.0.as_str())
        })
    };
    let title = if matches!(popup.closure, Some(Closure::Review(_))) {
        Some("herdr-picker-close-review")
    } else if popup.review.is_some() {
        Some("herdr-picker-review")
    } else if popup.addition.is_some() {
        Some("herdr-picker-add-review")
    } else {
        None
    };
    let view = view::View {
        tab: popup.tab,
        header: popup.place.key(),
        panes: popup
            .panes
            .iter()
            .map(|pane| view::Pane {
                node: &pane.node,
                id: &pane.id,
                label: &pane.label,
                state: pane.state,
                activity: pane.activity,
                agent: pane.agent,
                group: pane
                    .group
                    .as_ref()
                    .map(|(id, name)| (id.as_str(), name.as_str())),
                source: pane.source,
                visible: pane.place == popup.place,
                planned_role: planned_role(pane),
            })
            .collect(),
        seats: popup
            .seats
            .iter()
            .map(|seat| view::Seat {
                run_id: &seat.run_id,
                member_id: &seat.member_id,
                role: &seat.role,
                team_name: seat.team_name.as_deref(),
            })
            .collect(),
        team_index: popup.team_index,
        team: current.map(|team| team_view(&team.status)),
        teams: view::Teams {
            rows: popup
                .teams
                .rows
                .iter()
                .map(|team| view::ListedTeam {
                    team_id: &team.team_id,
                    team_name: team.team_name.as_deref(),
                })
                .collect(),
            focus: popup.teams.focus,
            has_more: !popup.teams.next.is_empty(),
            detail: popup.teams.detail.as_ref().map(team_view),
            loaded: popup.teams.loaded,
            loading: popup.team_load.is_some(),
        },
        settings: view::Settings {
            readable: settings.is_some(),
            endpoint: settings.and_then(|settings| settings.endpoint.as_deref()),
            endpoint_source: settings.and_then(|settings| settings.endpoint_source.as_deref()),
            language_source: settings.and_then(|settings| settings.language_source.as_deref()),
            node_registered: node.is_some_and(Result::is_ok),
            diagnostic: node.and_then(|node| node.as_ref().err().copied()),
        },
        draft: view::Draft {
            focus: popup.draft.focus,
            path: &popup.draft.path,
            name: &popup.draft.name,
            roles: formation.map(|formation| {
                formation
                    .roles
                    .iter()
                    .map(|role| role.id.0.as_str())
                    .collect()
            }),
            can_pick: current.is_some_and(super::seats::Team::can_add)
                && focused.is_some_and(|pane| pane.binding.is_some()),
            can_name_role: current
                .zip(focused)
                .is_some_and(|(team, pane)| team.can_name_role(pane)),
            can_review: popup.seats.is_empty()
                || current.is_some_and(|team| team.selected_bindings().next().is_some()),
            can_edit: focused
                .and_then(|pane| pane.binding.as_ref())
                .is_some_and(|binding| {
                    if popup.seats.is_empty() {
                        formation.is_some()
                    } else {
                        current.is_some_and(|team| {
                            team.selected(binding).is_some_and(|role| {
                                team.status.vacant_role_ids.iter().any(|id| id == role)
                            })
                        })
                    }
                }),
        },
        review: view::Review {
            title,
            active: popup.review.is_some()
                || popup.addition.is_some()
                || popup.closure.is_some()
                || popup.outcome.is_some()
                || popup.addition_result.is_some(),
            status: match &popup.closure {
                Some(Closure::Review(review)) if review.can_close() => {
                    Some("herdr-picker-close-ready")
                }
                Some(Closure::Review(_)) => Some("herdr-picker-close-blocked"),
                _ => None,
            },
            fits: review_fits(popup, catalog, width, height),
            scroll: popup.review_scroll,
            editing: popup.edit.is_some(),
            show_message: popup.closure.is_none(),
            render: &render_review,
        },
        enrolled: popup.enrolled.is_some(),
        loading: popup.loading(),
        can_close: current.is_some_and(super::seats::Team::is_coordinator),
        can_add: current.is_some_and(super::seats::Team::can_add),
        planned_count: current.map_or(0, |team| team.selected_bindings().count()),
        message: popup.message,
        pane_message: popup.pane_message,
        open_shortcuts: popup.open_shortcuts.as_deref(),
        directory: popup.directory.as_ref(),
    };
    let count = |key: &str, number: usize, shown: usize| {
        catalog
            .render(
                key,
                &[
                    ("n", MessageValue::Text(&number.to_string())),
                    ("shown", MessageValue::Text(&shown.to_string())),
                ],
            )
            .unwrap_or_default()
    };
    let more = |number| {
        catalog
            .render(
                "herdr-picker-seats-more",
                &[(
                    "n",
                    MessageValue::Number(f64::from(u32::try_from(number).unwrap_or(u32::MAX))),
                )],
            )
            .unwrap_or_default()
    };
    view::draw(
        output,
        &view,
        width,
        height,
        &view::Display {
            label: &t,
            count: &count,
            more: &more,
            language: match language {
                Language::English => "herdr-picker-language-en",
                Language::Japanese => "herdr-picker-language-ja",
            },
            colors: style.color_count(),
            logo: &|width, height| PICKER_LOGO.render(width, height, style),
            clip,
            plain,
            wrap,
        },
    )
}

fn team_view(status: &azami_client::ReadRunStatusResponse) -> view::Team<'_> {
    view::Team {
        run_id: &status.run_id,
        team_name: status.team_name.as_deref(),
        seated_roles: status.seated_roles.try_into().unwrap_or(usize::MAX),
        members: status.member_overview.as_option().map(|overview| {
            overview
                .members
                .iter()
                .map(|member| view::Member {
                    member_id: &member.member_id,
                    role_id: &member.role_id,
                    is_coordinator: member.is_coordinator == Some(true),
                    seat: member.seat.as_option().map(|seat| view::MemberPlace {
                        node_id: &seat.node_id,
                        pane_id: &seat.pane_id,
                        node_display_name: seat.node_display_name.as_deref(),
                    }),
                    activity: match member.observation.as_option() {
                        Some(observation) if observation.continuity == "stale" => {
                            view::MemberActivity::Stale
                        }
                        Some(observation) if observation.available => {
                            view::MemberActivity::Available(Activity::observed(
                                observation.activity.as_deref(),
                            ))
                        }
                        _ => view::MemberActivity::Unavailable,
                    },
                })
                .collect()
        }),
        vacant_roles: &status.vacant_role_ids,
    }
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

fn closure_team_heading(
    review: &super::seats::ClosureReview,
    t: &impl Fn(&str) -> String,
    width: u16,
) -> Vec<String> {
    let status = &review.status;
    let name = status.team_name.as_deref().unwrap_or(&status.run_id);
    wrap(&format!("{}  {name}", t("herdr-picker-name")), width)
}

fn review(
    popup: &Popup,
    t: &impl Fn(&str) -> String,
    height: usize,
    width: u16,
) -> Option<(Vec<String>, String)> {
    if let Some(closure) = &popup.closure {
        let mut heading = Vec::new();
        let mut lines = Vec::new();
        let controls = match closure {
            Closure::Review(review) => {
                let status = &review.status;
                heading = closure_team_heading(review, t, width);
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
        let scroll_height = height.saturating_sub(heading.len());
        heading.extend(review_window(lines, popup.review_scroll, scroll_height));
        return Some((heading, t(controls)));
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
        if let Some(failure) = &addition.failure {
            let report = failure.report();
            // Keep retries inside the Picker so they retain the confirmed window bindings.
            lines.extend(report.next_commands.into_iter().map(str::to_owned));
        }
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
        Activity::Done => notice::Activity::Done,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scrolled_close_review_keeps_the_team_name_visible() {
        let mut popup = Popup::start(Err(crate::Failure::InvalidArguments));
        let team = "release-team";
        popup.closure = Some(Closure::Review(Box::new(
            super::super::seats::ClosureReview {
                status: azami_client::ReadRunStatusResponse {
                    team_name: Some(team.into()),
                    ..Default::default()
                },
                command: "close-fixture".into(),
                previous_correction: None,
            },
        )));
        let catalog = super::super::product_catalog(Language::English).unwrap();
        let text = |key: &str| label(&catalog, key);
        let (first, _) = review(&popup, &text, 6, 32).unwrap();
        popup.review_scroll = usize::MAX;
        let (last, _) = review(&popup, &text, 6, 32).unwrap();
        assert_ne!(first[..6], last[..6]);
        assert!(last[..6].iter().any(|row| row.contains(team)), "{last:?}");
    }
}
