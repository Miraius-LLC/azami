use azami_client::{
    Client, ObservationFreshness, PickerPaneObservation, ReadPickerViewRequest,
    ReadPickerViewResponse,
};

use super::{OpenError, Pane, PaneTarget, Picker, PickerClient, Run, View, identity_pending};

impl<'a, C: PickerClient> Picker<'a, C> {
    /// Open a draft using the server view for the selected Run or Formation.
    ///
    /// The caller provides Role order from the Formation definition when starting
    /// a Run. An active Run gets its Role order from the server.
    pub async fn open_from_server(
        submitter: &'a mut C,
        server: &Client,
        run: Run,
        definition_roles: Vec<String>,
    ) -> Result<Self, OpenError> {
        let request = ReadPickerViewRequest {
            run_id: match &run {
                Run::New { .. } => None,
                Run::Active { id, .. } => Some(id.clone()),
            },
            ..Default::default()
        };
        let response = server
            .read_picker_view(request)
            .await
            .map_err(OpenError::Read)?;
        Self::open(submitter, server_view(run, definition_roles, response))
    }
}

fn server_view(run: Run, definition_roles: Vec<String>, response: ReadPickerViewResponse) -> View {
    let seating = response.seating.as_option();
    // The shared client has already checked seating against the requested Run.
    let (roles, seating_plan_revision) = match seating {
        Some(seating) => (
            seating.role_ids.clone(),
            Some(seating.seating_plan_revision.clone()),
        ),
        None => (definition_roles, None),
    };
    let panes = response
        .panes
        .iter()
        .filter_map(|observation| {
            let pane = observation.pane.as_option()?;
            let session = pane.session.as_option();
            let seat = seating
                .into_iter()
                .flat_map(|seating| &seating.seats)
                .find(|seat| {
                    seat.node_id == observation.node_id
                        && seat.pane_id == pane.pane_id
                        && session.is_some_and(|session| seat.session_id == session.session_id)
                });
            let freshness = match observation.freshness {
                status if status == ObservationFreshness::Current => ObservationFreshness::Current,
                status if status == ObservationFreshness::Stale => ObservationFreshness::Stale,
                _ => ObservationFreshness::Unspecified,
            };
            Some(Pane {
                target: observed_target(observation)?,
                label: pane.label.clone().unwrap_or_default(),
                freshness,
                agent_runtime_id: session.and_then(|session| session.agent_runtime_id.clone()),
                activity: session.and_then(|session| session.activity.clone()),
                seating_issue: observation.seating_issue.as_option().cloned(),
                role: seat.and_then(|seat| roles.iter().position(|role| *role == seat.role_id)),
            })
        })
        .collect();

    View {
        run,
        roles,
        panes,
        seating_plan_revision,
    }
}

fn observed_target(observation: &PickerPaneObservation) -> Option<PaneTarget> {
    let pane = observation.pane.as_option()?;
    let session = pane.session.as_option();
    let current = session.is_some() && observation.freshness == ObservationFreshness::Current;
    Some(PaneTarget {
        node_id: observation.node_id.clone(),
        pane_id: pane.pane_id.clone(),
        session_id: session.map(|session| session.session_id.clone()),
        binding_revision: observation.binding_revision.clone().filter(|_| current),
    })
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum TargetSelectionError {
    #[error("the label does not identify one verified seating target")]
    Invalid,
    #[error("the agent session has not been reported")]
    IdentityPending,
}

/// Resolve an exact label against the same observed targets the picker uses.
pub(crate) fn target_by_label(
    view: &ReadPickerViewResponse,
    label: &str,
) -> Result<PaneTarget, TargetSelectionError> {
    let mut matches = view.panes.iter().filter(|observation| {
        observation
            .pane
            .as_option()
            .and_then(|pane| pane.label.as_deref())
            == Some(label)
    });
    let observation = matches.next().ok_or(TargetSelectionError::Invalid)?;
    if matches.next().is_some() {
        return Err(TargetSelectionError::Invalid);
    }
    let target = observed_target(observation).ok_or(TargetSelectionError::Invalid)?;
    if observation.freshness == ObservationFreshness::Current
        && target.session_id.is_none()
        && observation
            .seating_issue
            .as_option()
            .is_some_and(identity_pending)
    {
        return Err(TargetSelectionError::IdentityPending);
    }
    target
        .binding_revision
        .is_some()
        .then_some(target)
        .ok_or(TargetSelectionError::Invalid)
}

#[cfg(test)]
mod tests {
    use azami_client::{
        ObservedPane, ObservedSession, PickerPaneObservation, PickerSeat, PickerSeating,
    };

    use super::*;

    fn observation(
        node: &str,
        session: &str,
        freshness: ObservationFreshness,
    ) -> PickerPaneObservation {
        PickerPaneObservation {
            node_id: node.into(),
            pane: ObservedPane {
                pane_id: "pane".into(),
                label: Some("Editor".into()),
                session: ObservedSession {
                    session_id: session.into(),
                    agent_runtime_id: Some("agent".into()),
                    activity: Some("working".into()),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            }
            .into(),
            freshness: freshness.into(),
            binding_revision: Some("binding-revision".into()),
            ..Default::default()
        }
    }

    #[test]
    fn active_view_applies_server_order_and_matches_the_full_binding() {
        let response = ReadPickerViewResponse {
            panes: vec![
                observation(
                    "other-node",
                    "seated-session",
                    ObservationFreshness::Current,
                ),
                observation("node", "replacement", ObservationFreshness::Stale),
                observation(
                    "retained-node",
                    "seated-session",
                    ObservationFreshness::Current,
                ),
            ],
            seating: PickerSeating {
                run_id: "run".into(),
                seating_plan_revision: "seat-revision".into(),
                role_ids: vec!["lead".into(), "reviewer".into()],
                seats: vec![
                    PickerSeat {
                        role_id: "lead".into(),
                        node_id: "node".into(),
                        pane_id: "pane".into(),
                        session_id: "seated-session".into(),
                        ..Default::default()
                    },
                    PickerSeat {
                        role_id: "reviewer".into(),
                        node_id: "retained-node".into(),
                        pane_id: "pane".into(),
                        session_id: "seated-session".into(),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        let view = server_view(
            Run::Active {
                id: "run".into(),
                formation: "Release".into(),
                started_at: "2026-12-08 12:00 UTC".into(),
            },
            vec!["ignored".into()],
            response,
        );

        assert_eq!(view.roles, ["lead", "reviewer"]);
        assert_eq!(view.seating_plan_revision.as_deref(), Some("seat-revision"));
        assert_eq!(view.panes[0].role, None);
        assert_eq!(view.panes[1].role, None);
        assert_eq!(view.panes[1].target.binding_revision, None);
        assert_eq!(view.panes[1].freshness, ObservationFreshness::Stale);
        assert_eq!(view.panes[1].agent_runtime_id.as_deref(), Some("agent"));
        assert_eq!(view.panes[1].activity.as_deref(), Some("working"));
        assert_eq!(view.panes[2].role, Some(1));
        assert_eq!(
            view.panes[2].target.binding_revision.as_deref(),
            Some("binding-revision")
        );
    }

    #[test]
    fn new_view_uses_definition_order_and_has_no_seating_revision() {
        let response = ReadPickerViewResponse {
            panes: vec![observation(
                "node",
                "session",
                ObservationFreshness::Current,
            )],
            ..Default::default()
        };
        let view = server_view(
            Run::New {
                formation: "Release".into(),
            },
            vec!["reviewer".into(), "lead".into()],
            response,
        );

        assert_eq!(view.roles, ["reviewer", "lead"]);
        assert_eq!(view.seating_plan_revision, None);
        assert_eq!(view.panes[0].role, None);
        assert_eq!(view.panes[0].label, "Editor");
        assert_eq!(view.panes[0].freshness, ObservationFreshness::Current);
    }
}
