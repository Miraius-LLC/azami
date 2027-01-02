//! Poll Picker reads alongside terminal input so leaving a view cancels its load.

use std::{future::Future, pin::Pin, sync::Arc};

use tokio::sync::mpsc;

use super::{
    bundled::{Seat, Source, Team, Update},
    panes::Pane,
};

/// Popup guidance for refused creation and seating operations.
#[doc(hidden)]
pub fn create_refusal(code: &str) -> &'static str {
    match code {
        "team_name_conflict" => "herdr-picker-create-name-conflict",
        "target_session_ineligible" | "seating_plan_stale" | "target_selection_changed" => {
            "herdr-picker-create-changed"
        }
        "run_actor_required"
        | "client_authentication_failed"
        | "client_member_credential_rejected" => "herdr-picker-create-denied",
        "client_protocol_incompatible" => "herdr-picker-incompatible",
        "client_unavailable" | "client_deadline_exceeded" => "herdr-picker-create-connection",
        "ledger_contains_secret" => "herdr-picker-secret",
        _ => "herdr-picker-create-refused",
    }
}
pub const READ_TIMEOUT: &str = "herdr-picker-read-timeout";
pub const SOURCE_OBSERVATION: &str = "herdr-picker-source-observation";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaneReadFailure {
    SourceObservation,
    Timeout,
    /// A catalog key for a failure that needs no special read handling.
    Message(&'static str),
}

impl PaneReadFailure {
    pub fn label(self) -> &'static str {
        match self {
            Self::SourceObservation => SOURCE_OBSERVATION,
            Self::Timeout => READ_TIMEOUT,
            Self::Message(key) => key,
        }
    }
}

/// Display guidance for typed outcomes reported by the executable backend.
#[derive(Clone, Copy)]
pub enum BackendNotice {
    EndpointMissing,
    EnrollmentMissing,
    EnrollmentUnreadable,
    EndpointUnavailable,
    SettingsUnavailable,
    Connect,
    Incompatible,
    TeamReadDenied,
    AdditionUnknown,
    AdditionChanged,
    SourceUnavailable,
    AdjustmentRefused,
    CreationChanged,
    /// The reviewed windows could not be checked in time, so nothing was sent.
    CreationUnchecked,
    ReadError,
    ReadDenied,
}

impl BackendNotice {
    pub fn label(self) -> &'static str {
        match self {
            Self::EndpointMissing => "herdr-picker-endpoint-help",
            Self::EnrollmentMissing => "herdr-picker-node-missing",
            Self::EnrollmentUnreadable => "herdr-picker-node-unreadable",
            Self::EndpointUnavailable => "herdr-picker-node-endpoint",
            Self::SettingsUnavailable => "herdr-picker-settings-error",
            Self::Connect => "herdr-picker-create-connect",
            Self::Incompatible => "herdr-picker-incompatible",
            Self::TeamReadDenied => "herdr-picker-team-status-denied",
            Self::AdditionUnknown => "herdr-picker-add-unknown",
            Self::AdditionChanged => "herdr-picker-add-changed",
            Self::SourceUnavailable => "herdr-picker-source-unavailable",
            Self::AdjustmentRefused => "herdr-picker-adjust-refused",
            Self::CreationChanged => "herdr-picker-create-changed",
            Self::CreationUnchecked => "herdr-picker-create-unchecked",
            Self::ReadError => "herdr-picker-read-error",
            Self::ReadDenied => "herdr-picker-denied",
        }
    }

    pub fn read_failure(self) -> PaneReadFailure {
        PaneReadFailure::Message(self.label())
    }
}

pub type Pending<T> = Pin<Box<dyn Future<Output = T>>>;

pub struct Updates<T> {
    read: Option<Pending<()>>,
    updates: mpsc::UnboundedReceiver<T>,
}

impl<T> Updates<T> {
    pub fn start<R: Future<Output = ()> + 'static>(
        read: impl FnOnce(mpsc::UnboundedSender<T>) -> R,
    ) -> Self {
        let (send, updates) = mpsc::unbounded_channel();
        Self {
            read: Some(Box::pin(read(send))),
            updates,
        }
    }

    pub async fn next(&mut self) -> T {
        std::future::poll_fn(|cx| {
            if let Some(read) = &mut self.read
                && read.as_mut().poll(cx).is_ready()
            {
                self.read = None;
            }
            self.updates
                .poll_recv(cx)
                .map(|update| update.expect("Pane load sends its final update before closing"))
        })
        .await
    }
}

pub struct Directory<Row, Detail> {
    pub rows: Vec<Row>,
    pub focus: usize,
    pub next: String,
    pub detail: Option<Detail>,
    pub loaded: bool,
}

impl<Row, Detail> Default for Directory<Row, Detail> {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            focus: 0,
            next: String::new(),
            detail: None,
            loaded: false,
        }
    }
}

impl<Row, Detail> Directory<Row, Detail> {
    pub fn discard<Page>(&mut self, pending: &mut Option<Pending<Page>>) {
        *self = Self::default();
        *pending = None;
    }

    pub fn apply_page(
        &mut self,
        more: bool,
        rows: Vec<Row>,
        next: String,
        id: impl Fn(&Row) -> &str,
        order: impl FnOnce(&mut [Row]),
    ) {
        let selected = self.rows.get(self.focus).map(|row| id(row).to_owned());
        if !more {
            self.rows.clear();
            self.detail = None;
        }
        let mut positions: std::collections::HashMap<_, _> = self
            .rows
            .iter()
            .enumerate()
            .map(|(index, row)| (id(row).to_owned(), index))
            .collect();
        for row in rows {
            let index = *positions
                .entry(id(&row).to_owned())
                .or_insert(self.rows.len());
            if let Some(previous) = self.rows.get_mut(index) {
                *previous = row;
            } else {
                self.rows.push(row);
            }
        }
        self.next = next;
        order(&mut self.rows);
        self.focus = selected
            .and_then(|selected| self.rows.iter().position(|row| id(row) == selected))
            .unwrap_or_default();
        self.loaded = true;
    }

    pub fn move_focus(&mut self, forward: bool) {
        self.focus = if forward {
            (self.focus + 1).min(self.rows.len().saturating_sub(1))
        } else {
            self.focus.saturating_sub(1)
        };
        self.detail = None;
    }
}

pub async fn finish_pane_read(
    panes: impl Future<Output = Result<bool, PaneReadFailure>>,
    team: impl Future<Output = Result<(), PaneReadFailure>>,
) -> Option<PaneReadFailure> {
    tokio::pin!(panes, team);
    let (panes, team) = tokio::select! {
        biased;
        panes = &mut panes => {
            if panes == Err(PaneReadFailure::SourceObservation) {
                return Some(PaneReadFailure::SourceObservation);
            }
            let team = if panes == Ok(true) { Ok(()) } else { team.await };
            (panes, team)
        }
        team = &mut team => (panes.await, team),
    };
    if panes == Err(PaneReadFailure::SourceObservation) {
        Some(PaneReadFailure::SourceObservation)
    } else if panes == Ok(true) {
        None
    } else if panes == Err(PaneReadFailure::Timeout) || team == Err(PaneReadFailure::Timeout) {
        Some(PaneReadFailure::Timeout)
    } else {
        panes.err().or_else(|| team.err())
    }
}

/// Publish scoped read results in the order the Picker consumes them.
pub async fn publish_member_view<E, T>(
    panes: impl Future<Output = Result<(Source<E>, Vec<Pane>), PaneReadFailure>>,
    teams: impl Future<Output = Result<Vec<(Seat, T)>, PaneReadFailure>>,
    read_team: impl AsyncFnOnce(T) -> (Team<T>, Result<(), PaneReadFailure>),
    team_index: usize,
    updates: &mpsc::UnboundedSender<Update<E, T>>,
) -> Option<PaneReadFailure> {
    let panes = async move {
        let (source, panes) = panes.await?;
        let vacant_source = panes
            .iter()
            .filter_map(Pane::vacancy)
            .any(|binding| source.is_source(binding));
        let _ = updates.send(Update::Panes(source.node.clone(), panes));
        let _ = updates.send(Update::Enrolled(Some(Arc::new(source))));
        Ok(vacant_source)
    };
    let teams = async move {
        let mut teams = teams.await?;
        teams.sort_by(|(left, _), (right, _)| {
            (&left.run_id, &left.member_id).cmp(&(&right.run_id, &right.member_id))
        });
        let index = team_index.min(teams.len().saturating_sub(1));
        let mut selected = None;
        let seats = teams
            .into_iter()
            .enumerate()
            .map(|(position, (seat, team))| {
                if index == position {
                    selected = Some(team);
                }
                seat
            })
            .collect();
        let _ = updates.send(Update::Seats(seats));
        let Some(selected) = selected else {
            return Ok(());
        };
        let (team, read) = read_team(selected).await;
        let _ = updates.send(Update::Team(Box::new(team)));
        read
    };
    finish_pane_read(panes, teams).await
}

pub enum ReadUpdate<Pane, Page> {
    Pane(Pane),
    Page(Page),
}

pub async fn next_ready<Pane, Page>(
    panes: &mut Option<Updates<Pane>>,
    directory: &mut Option<Pending<Page>>,
) -> ReadUpdate<Pane, Page> {
    let panes = async {
        match panes {
            Some(load) => load.next().await,
            None => std::future::pending().await,
        }
    };
    let directory = async {
        match directory {
            Some(read) => read.await,
            None => std::future::pending().await,
        }
    };
    tokio::select! {
        update = panes => ReadUpdate::Pane(update),
        page = directory => ReadUpdate::Page(page),
    }
}

#[cfg(test)]
mod tests {
    use super::{Directory, PaneReadFailure, Pending, finish_pane_read};

    #[test]
    fn discarding_the_team_directory_cancels_its_in_flight_page() {
        let mut directory = Directory {
            rows: vec!["old team"],
            focus: 0,
            next: "old cursor".into(),
            detail: Some("old detail"),
            loaded: true,
        };
        let (reply, response) = tokio::sync::oneshot::channel::<String>();
        let mut loading: Option<Pending<String>> =
            Some(Box::pin(async move { response.await.unwrap() }));
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(
            loading
                .as_mut()
                .unwrap()
                .as_mut()
                .poll(&mut context)
                .is_pending()
        );
        directory.discard(&mut loading);
        assert!(directory.rows.is_empty());
        assert!(directory.next.is_empty());
        assert!(directory.detail.is_none());
        assert!(!directory.loaded);
        assert!(loading.is_none());
        assert!(reply.send("old page".into()).is_err());
    }

    #[tokio::test]
    async fn vacant_window_wins_even_when_the_team_read_times_out_first() {
        let message = finish_pane_read(
            async {
                tokio::task::yield_now().await;
                Ok(true)
            },
            async { Err(PaneReadFailure::Timeout) },
        )
        .await;
        assert_eq!(message, None);
    }

    #[tokio::test]
    async fn preserves_a_source_observation_failure_when_the_team_read_times_out() {
        let message = finish_pane_read(async { Err(PaneReadFailure::SourceObservation) }, async {
            Err(PaneReadFailure::Timeout)
        })
        .await;
        assert_eq!(message, Some(PaneReadFailure::SourceObservation));
    }
}

#[cfg(test)]
mod member_view_tests {
    use super::*;
    use crate::picker::bundled::Status;

    #[test]
    fn backend_notices_preserve_the_picker_recovery_guidance() {
        for (notice, label) in [
            (BackendNotice::EndpointMissing, "herdr-picker-endpoint-help"),
            (
                BackendNotice::EnrollmentMissing,
                "herdr-picker-node-missing",
            ),
            (
                BackendNotice::EnrollmentUnreadable,
                "herdr-picker-node-unreadable",
            ),
            (
                BackendNotice::EndpointUnavailable,
                "herdr-picker-node-endpoint",
            ),
            (
                BackendNotice::SettingsUnavailable,
                "herdr-picker-settings-error",
            ),
            (BackendNotice::Connect, "herdr-picker-create-connect"),
            (BackendNotice::Incompatible, "herdr-picker-incompatible"),
            (
                BackendNotice::TeamReadDenied,
                "herdr-picker-team-status-denied",
            ),
            (BackendNotice::AdditionUnknown, "herdr-picker-add-unknown"),
            (BackendNotice::AdditionChanged, "herdr-picker-add-changed"),
            (
                BackendNotice::SourceUnavailable,
                "herdr-picker-source-unavailable",
            ),
            (
                BackendNotice::AdjustmentRefused,
                "herdr-picker-adjust-refused",
            ),
            (
                BackendNotice::CreationChanged,
                "herdr-picker-create-changed",
            ),
            (BackendNotice::ReadError, "herdr-picker-read-error"),
            (BackendNotice::ReadDenied, "herdr-picker-denied"),
        ] {
            assert_eq!(notice.label(), label);
            assert_eq!(notice.read_failure().label(), label);
        }
    }

    #[tokio::test]
    async fn member_view_publishes_sorted_seats_and_clamps_the_selected_team() {
        let (send, mut updates) = mpsc::unbounded_channel();
        let seat = |run_id: &str| Seat {
            run_id: run_id.to_owned(),
            member_id: "member".into(),
            role: "reviewer".into(),
            team_name: None,
        };
        let result = publish_member_view(
            async {
                Ok((
                    Source {
                        node: "node".into(),
                        pane: "source".into(),
                        session: "session".into(),
                        token: (),
                    },
                    Vec::new(),
                ))
            },
            async { Ok(vec![(seat("b"), "b"), (seat("a"), "a")]) },
            async |token| {
                (
                    Team {
                        status: Status::default(),
                        can_add: false,
                        is_coordinator: false,
                        token,
                    },
                    Err(PaneReadFailure::Timeout),
                )
            },
            7,
            &send,
        )
        .await;
        assert_eq!(result, Some(PaneReadFailure::Timeout));
        assert!(matches!(updates.try_recv(), Ok(Update::Panes(node, _)) if node == "node"));
        assert!(matches!(updates.try_recv(), Ok(Update::Enrolled(Some(_)))));
        assert!(matches!(
            updates.try_recv(),
            Ok(Update::Seats(seats)) if seats.iter().map(|seat| seat.run_id.as_str()).eq(["a", "b"])
        ));
        assert!(matches!(updates.try_recv(), Ok(Update::Team(team)) if team.token == "b"));
    }
}
