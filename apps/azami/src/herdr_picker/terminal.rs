use std::io::{self, IsTerminal as _, Write};

use azami_cli::{Failure, Language};
use azami_i18n::{Catalog, MessageValue};
use azami_message::formation as notice;
use azami_plugin_herdr::picker::{
    Activity,
    modal::{self, Modal},
    reads::{self, ReadUpdate},
    terminal as view,
};
use crossterm::event::KeyCode;

use super::{Closure, Outcome, Popup, Tab, label};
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
        match reads::next_ready(&mut self.popup.pane_load, &mut self.popup.team_load).await {
            ReadUpdate::Pane(update) => self.popup.update_panes(update),
            ReadUpdate::Page(page) => self.popup.finish_teams(page),
        }
    }

    fn confirm_fits(&self, width: u16, height: u16) -> bool {
        review_fits(self.popup, self.catalog, width, height)
    }

    async fn key(&mut self, key: KeyCode) -> bool {
        self.popup.key(key).await
    }
}

fn review_fits(popup: &Popup, catalog: &Catalog, width: u16, height: u16) -> bool {
    if popup.tab != Tab::Picker {
        return true;
    }
    let close_name = match &popup.closure {
        Some(Closure::Review(review)) if review.can_close() => Some(
            review
                .status
                .team_name
                .as_deref()
                .unwrap_or(&review.status.run_id),
        ),
        _ => None,
    };
    modal::fits(
        width,
        height,
        popup
            .addition
            .as_ref()
            .map(|addition| addition.rows.len() * 2),
        popup
            .review
            .as_ref()
            .map(|intent| intent.formation.roles.len() + intent.seats.len()),
        close_name,
        &modal::Text {
            label: &|key| label(catalog, key),
            plain,
            wrap,
        },
    )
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

fn review(
    popup: &Popup,
    t: &impl Fn(&str) -> String,
    height: usize,
    width: u16,
) -> Option<(Vec<String>, String)> {
    let modal = if let Some(closure) = &popup.closure {
        let state = match closure {
            Closure::Review(review) => {
                let status = &review.status;
                let ready = review.can_close();
                let members = status
                    .member_overview
                    .as_option()
                    .map_or(&[][..], |overview| overview.members.as_slice());
                modal::Close::Review(modal::CloseReview {
                    name: status.team_name.as_deref().unwrap_or(&status.run_id),
                    seats: status.seated_roles,
                    ready,
                    open_members: members
                        .iter()
                        .filter(|member| !member.open_tasks.is_empty())
                        .count(),
                    open_tasks: status.open_assignments,
                    tasks: members
                        .iter()
                        .flat_map(|member| {
                            member.open_tasks.iter().map(|task| modal::OpenTask {
                                role: &member.role_id,
                                summary: task
                                    .summary
                                    .as_deref()
                                    .filter(|summary| !summary.is_empty()),
                                has_result: task.has_result,
                            })
                        })
                        .collect(),
                    unresolved_input: status.close_unresolved_input.as_deref(),
                    seats_changed: review.seats_changed,
                })
            }
            Closure::Unavailable => modal::Close::Unavailable,
            Closure::Finished(reply) => modal::Close::Finished {
                reported: reply.closure_notices_reported,
                pending: &reply.unconfirmed_notice_roles,
                no_window: &reply.notice_roles_without_window,
                capacity: &reply.notice_roles_over_capacity,
            },
            Closure::Refused(reason) => modal::Close::Refused(reason),
            Closure::Unknown(command) => modal::Close::Unknown(command),
        };
        let command = popup.team.as_ref().map(|team| {
            format!(
                "azami team close {}",
                azami_cli::quote_shell_word(&team.source().0.run)
            )
        });
        Modal::Close { state, command }
    } else if let Some(outcome) = &popup.outcome {
        match outcome {
            Outcome::Created { result, .. } => Modal::Created {
                name: &result.team_name,
                id: &result.run_id,
                status: result.formation_notice_status.as_deref(),
            },
            Outcome::Unknown(pending) => {
                Modal::Unknown(azami_client::start_run_id(&pending.command))
            }
        }
    } else if let Some(edit) = &popup.edit {
        Modal::Edit(edit)
    } else if let Some((_, status)) = &popup.addition_result {
        Modal::Added(status.as_deref())
    } else if let Some(addition) = &popup.addition {
        let preview = popup.seats.get(popup.team_index).and_then(|seat| {
            let rows = addition
                .rows
                .iter()
                .map(|row| notice::Seat {
                    member: &row.member,
                    role: &row.role,
                    window: Some(&row.label),
                    activity: activity(row.activity),
                })
                .collect::<Vec<_>>();
            let recorded = popup
                .team
                .as_ref()
                .and_then(|team| team.status.communication_tag.as_deref());
            crate::formation_copy::coordinator(
                notice::language(recorded, popup.language.tag()),
                seat.team_name.as_deref().unwrap_or("—"),
                &seat.role,
                &rows,
                true,
            )
        });
        Modal::Add {
            seats: addition
                .rows
                .iter()
                .map(|row| {
                    (
                        &*row.role,
                        modal::Placement {
                            label: &row.label,
                            node: &row.binding.node,
                            pane: &row.binding.pane,
                            row: Some(row.row),
                        },
                    )
                })
                .collect(),
            failure_message: addition.failure.as_ref().and_then(|failure| {
                matches!(failure, Failure::SeatingWindowOccupied { .. })
                    .then(|| failure.terminal_report(popup.language).message)
            }),
            next_commands: addition.failure.as_ref().map_or_else(Vec::new, |failure| {
                // Keep retries inside the Picker so they retain the confirmed window bindings.
                failure
                    .report()
                    .next_commands
                    .into_iter()
                    .map(str::to_owned)
                    .collect()
            }),
            preview,
            attempted: addition.attempted,
        }
    } else if let Some(intent) = &popup.review {
        let target = |binding| {
            popup
                .panes
                .iter()
                .enumerate()
                .find(|(_, pane)| pane.binding.as_ref() == Some(binding))
        };
        let mut seated = intent.seats.iter().peekable();
        let roles = intent
            .formation
            .roles
            .iter()
            .map(|role| {
                let placement = seated.next_if(|seat| seat.role == role.id.0).map(|seat| {
                    let window = target(&seat.binding);
                    modal::Placement {
                        node: &seat.binding.node,
                        pane: &seat.binding.pane,
                        label: window.map_or("", |(_, pane)| pane.label.as_str()),
                        row: window.map(|(index, _)| index),
                    }
                });
                modal::ReviewedRole {
                    role: &role.id.0,
                    placement,
                }
            })
            .collect();
        let rows = intent
            .seats
            .iter()
            .map(|seat| {
                let window = target(&seat.binding).map(|(_, pane)| pane);
                notice::Seat {
                    member: &seat.member,
                    role: &seat.role,
                    window: window.map(|pane| pane.label.as_str()),
                    activity: window
                        .map_or(notice::Activity::Unknown, |pane| activity(pane.activity)),
                }
            })
            .collect::<Vec<_>>();
        let preview = crate::formation_copy::coordinator(
            &intent.communication,
            &intent.name,
            &intent.formation.coordinator.0,
            &rows,
            false,
        );
        Modal::Create {
            name: &intent.name,
            roles,
            preview,
            enrolled: popup.enrolled.is_some(),
        }
    } else {
        return None;
    };
    Some(modal.render(
        &modal::Text {
            label: t,
            plain,
            wrap,
        },
        height,
        width,
        popup.review_scroll,
    ))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocked_close_shows_unavailable_task_description_and_member_command() {
        for (language, message) in [
            (Language::English, "Task description unavailable"),
            (Language::Japanese, "仕事の説明を表示できません"),
        ] {
            let catalog = super::super::product_catalog(language).unwrap();
            let command = "azami team close 'run:demo'";
            let modal = Modal::Close {
                state: modal::Close::Review(modal::CloseReview {
                    name: "demo",
                    seats: 1,
                    ready: false,
                    open_members: 1,
                    open_tasks: 1,
                    tasks: vec![modal::OpenTask {
                        role: "lead",
                        summary: None,
                        has_result: false,
                    }],
                    unresolved_input: None,
                    seats_changed: false,
                }),
                command: Some(command.into()),
            };
            let (rows, controls) = modal.render(
                &modal::Text {
                    label: &|key| label(&catalog, key),
                    plain,
                    wrap,
                },
                20,
                92,
                0,
            );
            assert!(rows.iter().any(|row| row.contains(message)), "{rows:?}");
            assert!(rows.iter().any(|row| row == command), "{rows:?}");
            assert_eq!(controls, label(&catalog, "herdr-picker-close-refresh-help"));
        }
    }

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
                seats_changed: false,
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
