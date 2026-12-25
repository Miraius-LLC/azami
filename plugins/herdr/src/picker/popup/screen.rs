use std::io::{self, Write};

use crossterm::event::KeyCode;

use super::{Closure, Outcome, Popup, Tab};
use crate::picker::{
    bundled::{Backend, Copy, PreviewSeat, Status},
    modal::{self, Modal},
    reads::{self, ReadUpdate},
    terminal as view,
};

pub(super) struct Session<'a, B: Backend> {
    pub(super) popup: &'a mut Popup<B>,
    pub(super) copy: &'a Copy<'a>,
}

impl<B: Backend> view::Session for Session<'_, B> {
    fn draw(&self, output: &mut impl Write, width: u16, height: u16) -> io::Result<()> {
        draw(output, self.popup, self.copy, width, height)
    }

    fn idle(&mut self) {
        self.popup.refresh_pending();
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
        review_fits(self.popup, self.copy, width, height)
    }

    async fn key(&mut self, key: KeyCode) -> bool {
        self.popup.key(key).await
    }
}

fn review_fits(popup: &Popup<impl Backend>, copy: &Copy<'_>, width: u16, height: u16) -> bool {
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
        popup.addition.as_ref().map(|addition| {
            addition.rows.len() * 2
                + addition.changes.removals.len()
                + usize::from(addition.changes.exchange.is_some()) * 2
        }),
        popup
            .review
            .as_ref()
            .map(|intent| intent.formation.roles.len() + intent.seats.len()),
        close_name,
        &modal::Text {
            label: copy.label,
            plain: copy.plain,
            wrap: copy.wrap,
        },
    )
}

pub(super) fn draw(
    output: &mut impl Write,
    popup: &Popup<impl Backend>,
    copy: &Copy<'_>,
    width: u16,
    height: u16,
) -> io::Result<()> {
    let t = copy.label;
    let render_review = |height, width| review(popup, copy, height, width);
    let current = popup.team.as_ref();
    let focused = popup.panes.get(popup.draft.focus);
    let node = (popup.tab == Tab::Settings).then(|| popup.backend.node_registered());
    let settings = popup.settings.as_ref();
    let planned_role = |pane: &super::Pane| {
        if let Some(team) = current {
            team.mark(pane)
        } else if pane.source && pane.vacancy().is_some() {
            Some("herdr-picker-mark-coordinator")
        } else if pane
            .binding
            .as_ref()
            .is_some_and(|binding| popup.draft.choice(binding).is_some())
        {
            Some("herdr-picker-mark-member")
        } else {
            None
        }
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
                group: if pane.place != popup.place {
                    Some(("other-seats", "herdr-picker-outside-seats"))
                } else {
                    pane.group
                        .as_ref()
                        .map(|(id, name)| (id.as_str(), name.as_str()))
                },
                source: pane.source,
                visible: popup.visible(pane),
                blocked_by_task: current
                    .and_then(|team| team.member_at(pane))
                    .is_some_and(|member| !member.open_tasks.is_empty()),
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
            node_registered: node.as_ref().is_some_and(Result::is_ok),
            diagnostic: node.and_then(Result::err),
        },
        draft: view::Draft {
            focus: popup.draft.focus,
            path: &popup.draft.path,
            name: &popup.draft.name,
            can_pick: focused.is_some_and(|pane| {
                pane.vacancy().is_some()
                    || current.is_some_and(|team| team.member_at(pane).is_some())
            }),
            can_review: popup.seats.is_empty()
                || current.is_some_and(|team| {
                    !team.draft.additions.is_empty()
                        || !team.draft.removals.is_empty()
                        || team.draft.promoted.is_some()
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
            fits: review_fits(popup, copy, width, height),
            scroll: popup.review_scroll,
            editing: popup.edit.is_some(),
            show_message: popup.closure.is_none(),
            render: &render_review,
        },
        enrolled: popup.enrolled.is_some(),
        loading: popup.loading(),
        can_close: current.is_some_and(|team| team.is_coordinator),
        button: popup.button,
        message: popup.message,
        pane_message: popup.pane_message,
        open_shortcuts: popup.open_shortcuts.as_deref(),
        directory: popup.directory.as_ref(),
    };
    view::draw(
        output,
        &view,
        width,
        height,
        &view::Display {
            label: t,
            count: copy.count,
            more: copy.more,
            language: copy.language,
            colors: copy.colors,
            logo: copy.logo,
            clip: copy.clip,
            plain: copy.plain,
            wrap: copy.wrap,
        },
    )
}

fn team_view(status: &Status) -> view::Team<'_> {
    view::Team {
        run_id: &status.run_id,
        team_name: status.team_name.as_deref(),
        seated_roles: status.seated_roles.try_into().unwrap_or(usize::MAX),
        activity_visible: status.activity_visible,
        members: status.members.as_ref().map(|members| {
            members
                .iter()
                .map(|member| view::Member {
                    member_id: &member.member_id,
                    role_id: &member.role_id,
                    is_coordinator: member.is_coordinator,
                    seat: member.seat.as_ref().map(|seat| view::MemberPlace {
                        node_id: &seat.node_id,
                        pane_id: &seat.pane_id,
                        node_display_name: seat.node_display_name.as_deref(),
                    }),
                    activity: member.activity,
                })
                .collect()
        }),
        vacant_roles: &status.vacant_role_ids,
    }
}

fn review(
    popup: &Popup<impl Backend>,
    copy: &Copy<'_>,
    height: usize,
    width: u16,
) -> Option<(Vec<String>, String)> {
    let modal = if let Some(closure) = &popup.closure {
        let state = match closure {
            Closure::Review(review) => {
                let status = &review.status;
                let ready = review.can_close();
                let members = status.members.as_deref().unwrap_or_default();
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
        let command = popup
            .team
            .as_ref()
            .map(|team| popup.backend.close_command(&team.token));
        Modal::Close { state, command }
    } else if let Some(outcome) = &popup.outcome {
        match outcome {
            Outcome::Created { result, .. } => Modal::Created {
                name: &result.team_name,
                id: &result.run_id,
                status: result.formation_notice_status.as_deref(),
            },
            Outcome::Unknown { run_id, .. } => Modal::Unknown(run_id.clone()),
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
                .map(|row| PreviewSeat {
                    member: &row.member,
                    role: &row.role,
                    window: Some(&row.label),
                    activity: row.activity,
                })
                .collect::<Vec<_>>();
            let recorded = popup
                .team
                .as_ref()
                .and_then(|team| team.status.communication_tag.as_deref());
            (copy.preview)(
                recorded.unwrap_or_default(),
                seat.team_name.as_deref().unwrap_or("—"),
                &seat.role,
                &rows,
                true,
            )
        });
        let mut adjustments = addition
            .changes
            .removals
            .iter()
            .map(|row| {
                format!(
                    "{} {} · {} / {}",
                    (copy.label)("herdr-picker-mark-remove"),
                    row.member,
                    row.node,
                    row.pane
                )
            })
            .collect::<Vec<_>>();
        if let Some([old, new]) = &addition.changes.exchange {
            adjustments.push(format!(
                "{} {} ({})",
                (copy.label)("herdr-picker-mark-member"),
                old.0.member,
                new.0.role
            ));
            adjustments.push(format!(
                "{} {} ({})",
                (copy.label)("herdr-picker-mark-coordinator"),
                new.0.member,
                old.0.role
            ));
        }
        if addition.changes_attempted && addition.failure.is_some() {
            if addition.additions_applied {
                adjustments.push((copy.label)("herdr-picker-additions-committed"));
            }
            adjustments.push((copy.label)("herdr-picker-adjust-remaining"));
        }
        Modal::Add {
            adjustments,
            seats: addition
                .rows
                .iter()
                .map(|row| {
                    (
                        row.role.as_str(),
                        modal::Placement {
                            label: &row.label,
                            node: &row.binding.node,
                            pane: &row.binding.pane,
                            row: Some(row.row),
                        },
                    )
                })
                .collect(),
            failure_message: addition
                .failure
                .as_ref()
                .and_then(|failure| failure.message.clone()),
            next_commands: addition
                .failure
                .as_ref()
                .map_or_else(Vec::new, |failure| failure.next_commands.clone()),
            preview,
            attempted: addition.attempted,
            stopped: addition.changes_attempted,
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
                let placement = seated.next_if(|seat| seat.role == *role).map(|seat| {
                    let window = target(&seat.binding);
                    modal::Placement {
                        node: &seat.binding.node,
                        pane: &seat.binding.pane,
                        label: window.map_or("", |(_, pane)| pane.label.as_str()),
                        row: window.map(|(index, _)| index),
                    }
                });
                modal::ReviewedRole { role, placement }
            })
            .collect();
        let rows = intent
            .seats
            .iter()
            .map(|seat| {
                let window = target(&seat.binding).map(|(_, pane)| pane);
                PreviewSeat {
                    member: &seat.member,
                    role: &seat.role,
                    window: window.map(|pane| pane.label.as_str()),
                    activity: window.map_or(crate::picker::Activity::Unknown, |pane| pane.activity),
                }
            })
            .collect::<Vec<_>>();
        let preview = (copy.preview)(
            &intent.communication,
            &intent.name,
            &intent.formation.coordinator,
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
            label: copy.label,
            plain: copy.plain,
            wrap: copy.wrap,
        },
        height,
        width,
        popup.review_scroll,
    ))
}
