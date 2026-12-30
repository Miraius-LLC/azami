use std::io::{self, Write};

use crossterm::event::KeyCode;

use super::{Closure, Outcome, Popup, Tab};
use crate::picker::{
    bundled::{Backend, Copy, Status},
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
        self.popup.refresh_unresolved();
    }

    fn loading(&self) -> bool {
        self.popup.pane_load.is_some()
            || self.popup.team_load.is_some()
            || self.popup.settings_load.is_some()
    }

    async fn apply_read(&mut self) {
        let settings = async {
            match &mut self.popup.settings_load {
                Some(read) => read.await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            update = reads::next_ready(&mut self.popup.pane_load, &mut self.popup.team_load) => {
                match update {
                    ReadUpdate::Pane(update) => self.popup.update_panes(update),
                    ReadUpdate::Page(page) => self.popup.finish_teams(page),
                }
            }
            details = settings => {
                self.popup.settings = Some(details);
                self.popup.settings_load = None;
            }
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
            addition.rows.len()
                + 1
                + addition.changes.removals.len()
                + usize::from(addition.changes.exchange.is_some()) * 2
        }),
        popup.review.as_ref().map(|intent| intent.seats.len() + 1),
        close_name,
        &modal::Text {
            label: &|key| copy.label(key),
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
    let t = &|key: &str| copy.label(key);
    let render_review = |height, width| review(popup, copy, height, width);
    let current = popup.team.as_ref();
    let focused = popup.panes.get(popup.draft.focus);
    let coordinator = popup.coordinator();
    let is_coordinator =
        |pane: &super::Pane| coordinator.is_some() && pane.vacancy() == coordinator;
    let planned_role = |pane: &super::Pane| {
        if let Some(team) = current {
            team.mark(pane)
        } else if is_coordinator(pane) {
            Some(view::SeatMark::Coordinator)
        } else {
            popup
                .draft
                .choice(pane.vacancy()?)
                .map(|_| view::SeatMark::Member)
        }
    };
    let planned_seat = |pane: &super::Pane| {
        let file = popup.draft.formation.as_ref()?;
        if current.is_some() {
            None
        } else if is_coordinator(pane) {
            Some(file.coordinator.as_str())
        } else {
            file.roles
                .iter()
                .filter(|role| **role != file.coordinator)
                .nth(popup.draft.choice(pane.vacancy()?)?)
                .map(String::as_str)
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
    let pane_message = focused
        .filter(|pane| current.is_some_and(|team| team.changed(pane)))
        .map(|_| super::Notice::Label("herdr-picker-seat-changed-help"))
        .or(popup.pane_message);
    let view = view::View {
        tab: popup.tab,
        header: popup.place.key(),
        panes: popup
            .panes
            .iter()
            .map(|pane| view::Pane {
                member: current.and_then(|team| team.member_at(pane)),
                label: &pane.label,
                state: pane.state,
                activity: pane.activity,
                agent: pane.agent,
                group: if pane.place != popup.place {
                    Some((view::OUTSIDE_SEATS_GROUP, "herdr-picker-outside-seats"))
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
                planned_seat: planned_seat(pane),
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
            rows: &popup.teams.rows,
            focus: popup.teams.focus,
            has_more: !popup.teams.next.is_empty(),
            detail: popup.teams.detail.as_ref().map(team_view),
            loaded: popup.teams.loaded,
            loading: popup.team_load.is_some(),
        },
        settings: popup.settings.as_ref(),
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
                        || team.draft.exchange.is_some()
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
        enrolled: popup.pane_data.node.is_some(),
        loading: popup.loading(),
        can_close: current.is_some_and(|team| team.is_coordinator),
        button: popup.button,
        message: popup.message.map(super::Notice::label),
        pane_message: pane_message.map(super::Notice::label),
        pane_read_timed_out: pane_message
            == Some(super::Notice::ReadFailure(super::PaneReadFailure::Timeout)),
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
            count: &|key, number, shown| copy.count(key, number, shown),
            language: copy.language_label(),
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
) -> Option<view::ReviewBody> {
    let window_caption = |node: &str, pane: &str, window: Option<&str>, session: &str| {
        window_name(&popup.panes, node, pane, window, session).unwrap_or_else(|| "—".into())
    };
    let modal = if let Some(closure) = &popup.closure {
        let state = match closure {
            Closure::Review(review) => {
                let status = &review.status;
                let ready = review.can_close();
                let members = status.members.as_deref().unwrap_or_default();
                let observed_members = popup
                    .team
                    .as_ref()
                    .filter(|team| team.status.run_id == status.run_id)
                    .and_then(|team| team.status.members.as_deref())
                    .unwrap_or_default();
                let member_name = |member: &super::Member| {
                    let observed_seat = member.seat.as_ref().and_then(|seat| {
                        observed_members.iter().find_map(|current| {
                            let current_seat = current.seat.as_ref()?;
                            (current.member_id == member.member_id
                                && current_seat.node_id == seat.node_id
                                && current_seat.pane_id == seat.pane_id
                                && (current_seat.window_id().is_some()
                                    || !current_seat.session().is_empty()))
                            .then_some(current_seat)
                        })
                    });
                    observed_seat
                        .and_then(|seat| {
                            window_name(
                                &popup.panes,
                                &seat.node_id,
                                &seat.pane_id,
                                seat.window_id(),
                                seat.session(),
                            )
                        })
                        .unwrap_or_else(|| (popup.member_label)(&member.member_id))
                };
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
                                member: member_name(member),
                                summary: task
                                    .summary
                                    .as_deref()
                                    .filter(|summary| !summary.is_empty()),
                                has_result: task.has_result,
                            })
                        })
                        .collect(),
                    unresolved_input: status.close_unresolved_input,
                    input_member: members
                        .iter()
                        .find(|member| {
                            Some(&member.member_id) == status.close_input_member.as_ref()
                        })
                        .map(member_name),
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
            Closure::Unknown(_) => modal::Close::Unknown,
        };
        Modal::Close(state)
    } else if let Some(outcome) = &popup.outcome {
        match outcome {
            Outcome::Created { result, .. } => Modal::Created {
                name: &result.team_name,
                status: result.formation_notice_status.as_deref(),
            },
            Outcome::Unknown { run_id, .. } => Modal::Unknown(run_id.clone()),
        }
    } else if let Some(edit) = &popup.edit {
        Modal::Edit(edit)
    } else if let Some((_, status)) = &popup.addition_result {
        Modal::Added(status.as_deref())
    } else if let Some(addition) = &popup.addition {
        let label = |key| copy.label(key);
        let row_status = |applied| {
            if applied {
                label("herdr-picker-change-applied")
            } else if addition.refused {
                label("herdr-picker-change-pending")
            } else if addition.changes_unknown {
                label("herdr-picker-change-unknown")
            } else {
                String::new()
            }
        };
        let mut rows = addition
            .rows
            .iter()
            .map(|row| {
                format!(
                    "{}{} ({}) → {}",
                    row_status(addition.additions_applied),
                    window_caption(
                        &row.binding.node,
                        &row.binding.pane,
                        row.binding.window_id(),
                        &row.binding.session,
                    ),
                    row.role,
                    label(view::role_key(false))
                )
            })
            .collect::<Vec<_>>();
        rows.extend(addition.changes.removals.iter().map(|row| {
            let absent = addition
                .observed_roles
                .as_ref()
                .is_some_and(|seats| seats.iter().all(|(member, _)| *member != row.member));
            format!(
                "{}{} ({}) {}",
                row_status(absent),
                window_caption(
                    &row.node,
                    &row.pane,
                    row.evidence.window.as_deref(),
                    &row.evidence.session,
                ),
                row.role,
                copy.label("herdr-picker-mark-remove")
            )
        }));
        if let Some([old, new]) = &addition.changes.exchange {
            for (from, to, coordinator) in [(old, new, false), (new, old, true)] {
                let observed = addition
                    .observed_roles
                    .iter()
                    .flatten()
                    .any(|(member, role)| *member == from.member && *role == to.role);
                rows.push(format!(
                    "{}{} ({}) → {}",
                    row_status(observed),
                    window_caption(
                        &from.node,
                        &from.pane,
                        from.evidence.window.as_deref(),
                        &from.evidence.session,
                    ),
                    to.role,
                    label(view::role_key(coordinator))
                ));
            }
        }
        let read_roles = addition.changes_unknown && addition.changes.exchange.is_some();
        let notice = if addition.refused {
            Some(label("herdr-picker-adjust-remaining"))
        } else if addition.changes_unknown {
            read_roles.then(|| label("herdr-picker-roles-observed"))
        } else if !addition.combined && !addition.rows.is_empty() {
            Some(if addition.changes.exchange.is_some() {
                label("herdr-picker-role-and-add-notice-summary")
            } else {
                label("herdr-picker-coordinator-notice-summary")
            })
        } else {
            addition
                .changes
                .exchange
                .as_ref()
                .map(|_| copy.label("herdr-picker-role-notice-summary"))
        };
        Modal::Add {
            rows,
            failure_message: addition
                .failure
                .as_ref()
                .and_then(|failure| failure.message.clone()),
            next_commands: addition
                .failure
                .as_ref()
                .map_or_else(Vec::new, |failure| failure.next_commands.clone()),
            notice,
            help: if addition.refused {
                "herdr-picker-adjust-refresh-help"
            } else if read_roles {
                "herdr-picker-adjust-roles-help"
            } else if addition.attempted || addition.changes_unknown {
                "herdr-picker-add-retry-help"
            } else {
                "herdr-picker-add-review-help"
            },
        }
    } else if let Some(intent) = &popup.review {
        let rows = intent
            .seats
            .iter()
            .map(|seat| {
                format!(
                    "{} ({}) → {}",
                    window_caption(
                        &seat.binding.node,
                        &seat.binding.pane,
                        seat.binding.window_id(),
                        &seat.binding.session,
                    ),
                    seat.role,
                    copy.label(view::role_key(seat.role == intent.formation.coordinator))
                )
            })
            .collect();
        Modal::Create {
            name: &intent.name,
            rows,
            notice: copy.label("herdr-picker-coordinator-notice-summary"),
            enrolled: popup.pane_data.node.is_some(),
        }
    } else {
        return None;
    };
    let first_heading = match &modal {
        Modal::Add { .. } => Some("herdr-picker-add-review"),
        Modal::Create { .. } => Some("herdr-picker-review"),
        _ => None,
    };
    let (lines, help) = modal.render(
        &modal::Text {
            label: &|key| copy.label(key),
            wrap: copy.wrap,
        },
        height,
        width,
        popup.review_scroll,
    );
    Some(view::ReviewBody {
        lines,
        help,
        first_heading,
    })
}

pub(super) fn window_name(
    panes: &[super::Pane],
    node: &str,
    pane: &str,
    id: Option<&str>,
    session: &str,
) -> Option<String> {
    let window = panes
        .iter()
        .find(|window| window.matches_window(node, pane, id, session))?;
    if panes
        .iter()
        .filter(|other| other.label == window.label)
        .take(2)
        .count()
        > 1
    {
        Some(format!("{} ({pane})", window.label))
    } else {
        Some(window.label.clone())
    }
}
