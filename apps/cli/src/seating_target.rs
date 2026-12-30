//! Seating targets derived from the server's pane observations.

use azami_client::{
    ObservationFreshness, PickerPaneObservation, ReadPickerViewResponse, SeatingIssue,
    SeatingIssueReason, SeatingRecoveryAction,
};

/// Pane identity and the precondition supplied by the server for its binding.
#[derive(Clone)]
pub struct PaneTarget {
    pub node_id: String,
    pub pane_id: String,
    pub session_id: Option<String>,
    pub window_id: Option<String>,
    pub binding_revision: Option<String>,
}

pub(crate) fn observed_target(observation: &PickerPaneObservation) -> Option<PaneTarget> {
    let pane = observation.pane.as_option()?;
    let session = pane
        .session
        .as_option()
        .filter(|session| !session.session_id.is_empty());
    let current = observation.freshness == ObservationFreshness::Current;
    Some(PaneTarget {
        node_id: observation.node_id.clone(),
        pane_id: pane.pane_id.clone(),
        session_id: session.map(|session| session.session_id.clone()),
        window_id: None,
        binding_revision: observation
            .binding_revision
            .clone()
            .filter(|revision| current && session.is_some() && !revision.is_empty()),
    })
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum TargetSelectionError {
    #[error("the label does not identify one verified seating target")]
    Invalid,
    #[error("the agent session has not been reported")]
    IdentityPending,
    #[error("the selected window observation is stale")]
    Stale,
    #[error("the selected window has no verified shared server connection")]
    SharedServerDisconnected,
}

/// Resolve an exact label or target ID against the observed targets the picker uses.
pub(crate) fn target_by_label(
    view: &ReadPickerViewResponse,
    label: &str,
    allow_window_only: bool,
) -> Result<PaneTarget, TargetSelectionError> {
    let observation = azami_formation::unique_window(
        label,
        view.panes.iter().filter_map(|item| {
            let pane = item.pane.as_option()?;
            let id = item.node_id == view.caller_node_id
                && (pane.pane_id == label || pane.alternate_target_id.as_deref() == Some(label));
            Some((item, pane.label.as_deref(), id))
        }),
    )
    .ok_or(TargetSelectionError::Invalid)?;
    verified_target(observation, allow_window_only)
}

fn verified_target(
    observation: &PickerPaneObservation,
    allow_window_only: bool,
) -> Result<PaneTarget, TargetSelectionError> {
    if observation.freshness == ObservationFreshness::Stale {
        return Err(TargetSelectionError::Stale);
    }
    if observation.freshness == ObservationFreshness::Current
        && observation.seating_issue.as_option().is_some_and(|issue| {
            issue.reason.as_known() == Some(SeatingIssueReason::SharedServerDisconnected)
        })
    {
        return Err(TargetSelectionError::SharedServerDisconnected);
    }
    let mut target = observed_target(observation).ok_or(TargetSelectionError::Invalid)?;
    if observation.freshness == ObservationFreshness::Current
        && target.session_id.is_none()
        && !observation.seating_issue.is_set()
        && let Some(window) = observation
            .pane
            .window_id
            .as_ref()
            .filter(|id| !id.is_empty())
        && let Some(revision) = observation
            .binding_revision
            .as_ref()
            .filter(|id| !id.is_empty())
    {
        if !allow_window_only {
            return Err(TargetSelectionError::IdentityPending);
        }
        target.window_id = Some(window.clone());
        target.binding_revision = Some(revision.clone());
        return Ok(target);
    }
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

/// Candidates for an addition with no explicit label, drawn from the same verified targets.
pub(crate) fn unseated_targets(
    view: &ReadPickerViewResponse,
) -> impl Iterator<Item = (&PickerPaneObservation, PaneTarget)> {
    view.panes.iter().filter_map(|observation| {
        let target = verified_target(observation, true).ok()?;
        let pane = observation.pane.as_option()?;
        let binding = azami_formation::SeatBinding {
            node_id: target.node_id.clone(),
            pane_id: target.pane_id.clone(),
            session_id: target.session_id.clone().unwrap_or_default(),
            window_id: pane.window_id.clone(),
        };
        let already_seated = view.seating.as_option().is_some_and(|seating| {
            seating.seats.iter().any(|seat| {
                binding.overlaps_seating(&azami_formation::SeatBinding {
                    node_id: seat.node_id.clone(),
                    pane_id: seat.pane_id.clone(),
                    session_id: seat.session_id.clone(),
                    window_id: seat.window_id.clone(),
                }) || (seat.node_id == binding.node_id
                    && seat.pane_id == binding.pane_id
                    && binding
                        .window_id
                        .as_ref()
                        .is_some_and(|window| seat.window_id.as_ref() == Some(window)))
            })
        });
        (!already_seated).then_some((observation, target))
    })
}

pub(crate) fn identity_pending(issue: &SeatingIssue) -> bool {
    issue.reason.as_known() == Some(SeatingIssueReason::IdentityPending)
        && issue.recovery_action.as_known() == Some(SeatingRecoveryAction::InteractWithAgent)
}

#[cfg(test)]
mod tests {
    use azami_client::{ObservedPane, ObservedSession};

    use super::*;

    #[test]
    fn exact_target_disambiguates_duplicate_labels_but_rejects_collisions() {
        let observed = |node: &str, id: &str, label: &str| PickerPaneObservation {
            node_id: node.into(),
            pane: ObservedPane {
                pane_id: id.into(),
                label: Some(label.into()),
                session: ObservedSession {
                    session_id: format!("session-{node}-{id}"),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            }
            .into(),
            freshness: ObservationFreshness::Current.into(),
            binding_revision: Some("revision".into()),
            ..Default::default()
        };
        let mut view = ReadPickerViewResponse {
            caller_node_id: "first".into(),
            panes: vec![
                observed("first", "violet", "Review"),
                observed("first", "amber", "Review"),
            ],
            ..Default::default()
        };
        assert!(matches!(
            target_by_label(&view, "Review", false),
            Err(TargetSelectionError::Invalid)
        ));
        let target = target_by_label(&view, "violet", false).expect("a unique exact target ID");
        assert_eq!(
            (target.node_id.as_str(), target.pane_id.as_str()),
            ("first", "violet")
        );

        view.panes.push(observed("second", "violet", "Other"));
        assert_eq!(
            target_by_label(&view, "violet", false).unwrap().node_id,
            "first"
        );
        assert_eq!(
            target_by_label(&view, "Other", false).unwrap().node_id,
            "second"
        );
        view.panes.pop();
        view.panes.push(observed("second", "jade", "violet"));
        assert!(matches!(
            target_by_label(&view, "violet", false),
            Err(TargetSelectionError::Invalid)
        ));
    }

    #[test]
    fn alternate_address_shares_the_exact_target_and_rejects_collisions() {
        let pane = |id: &str, label: &str, alias: Option<&str>| PickerPaneObservation {
            node_id: "node".into(),
            pane: ObservedPane {
                pane_id: id.into(),
                label: Some(label.into()),
                alternate_target_id: alias.map(str::to_owned),
                window_id: Some(format!("window-{id}")),
                ..Default::default()
            }
            .into(),
            freshness: ObservationFreshness::Current.into(),
            binding_revision: Some("revision".into()),
            ..Default::default()
        };
        let mut view = ReadPickerViewResponse {
            caller_node_id: "node".into(),
            panes: vec![pane("public", "Working window", Some("alternate"))],
            ..Default::default()
        };
        for selection in ["public", "Working window", "alternate"] {
            let target = target_by_label(&view, selection, true).unwrap();
            assert_eq!(target.pane_id, "public");
            assert_eq!(target.window_id.as_deref(), Some("window-public"));
            assert_eq!(target.binding_revision.as_deref(), Some("revision"));
        }
        for collision in [
            pane("alternate", "Other window", None),
            pane("other", "alternate", None),
            pane("other", "Other window", Some("alternate")),
        ] {
            view.panes.push(collision);
            assert!(matches!(
                target_by_label(&view, "alternate", true),
                Err(TargetSelectionError::Invalid)
            ));
            view.panes.pop();
        }
    }

    #[test]
    fn unlabeled_owned_launch_can_be_selected_by_its_exact_target() {
        let view = ReadPickerViewResponse {
            caller_node_id: "node".into(),
            panes: vec![PickerPaneObservation {
                node_id: "node".into(),
                pane: ObservedPane {
                    pane_id: "indigo".into(),
                    session: ObservedSession {
                        session_id: azami_client::OwnedSessionProvider::Codex
                            .session_id("11111111111111111111111111111111"),
                        ..Default::default()
                    }
                    .into(),
                    ..Default::default()
                }
                .into(),
                freshness: ObservationFreshness::Current.into(),
                binding_revision: Some("revision".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(
            target_by_label(&view, "indigo", false).unwrap().pane_id,
            "indigo"
        );
    }

    #[test]
    fn available_windows_follow_the_seated_session_across_panes_on_the_same_node() {
        let observed = |node: &str, pane: &str, session: &str| PickerPaneObservation {
            node_id: node.into(),
            pane: ObservedPane {
                pane_id: pane.into(),
                session: ObservedSession {
                    session_id: session.into(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            }
            .into(),
            freshness: ObservationFreshness::Current.into(),
            binding_revision: Some("revision".into()),
            ..Default::default()
        };
        let view = ReadPickerViewResponse {
            panes: vec![
                observed("node", "moved-pane", "seated"),
                observed("node", "original-pane", "replacement"),
                observed("other-node", "other-pane", "seated"),
            ],
            seating: azami_client::PickerSeating {
                seats: vec![azami_client::PickerSeat {
                    node_id: "node".into(),
                    pane_id: "original-pane".into(),
                    session_id: "seated".into(),
                    ..Default::default()
                }],
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        let panes: Vec<_> = unseated_targets(&view)
            .map(|(_, target)| target.pane_id)
            .collect();
        assert_eq!(panes, ["original-pane", "other-pane"]);
    }

    #[test]
    fn an_addition_without_a_window_excludes_the_same_seated_window_after_a_session_change() {
        let observed = |pane: &str, window: &str| PickerPaneObservation {
            node_id: "node".into(),
            pane: ObservedPane {
                pane_id: pane.into(),
                window_id: Some(window.into()),
                session: Some(ObservedSession {
                    session_id: format!("new-{pane}"),
                    ..Default::default()
                })
                .into(),
                ..Default::default()
            }
            .into(),
            freshness: ObservationFreshness::Current.into(),
            binding_revision: Some("revision".into()),
            ..Default::default()
        };
        let mut view = ReadPickerViewResponse {
            panes: vec![
                observed("seated", "original-window"),
                observed("vacant", "other-window"),
            ],
            seating: azami_client::PickerSeating {
                seats: vec![azami_client::PickerSeat {
                    node_id: "node".into(),
                    pane_id: "seated".into(),
                    session_id: "old-session".into(),
                    window_id: Some("original-window".into()),
                    ..Default::default()
                }],
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        let available = |view: &ReadPickerViewResponse| {
            unseated_targets(view)
                .map(|(_, target)| target.pane_id)
                .collect::<Vec<_>>()
        };
        assert_eq!(available(&view), ["vacant"]);
        view.panes[0] = observed("seated", "replacement-window");
        assert_eq!(available(&view), ["seated", "vacant"]);
    }

    #[test]
    fn exact_labels_preserve_binding_and_rejection_precedence() {
        let current = PickerPaneObservation {
            node_id: "node".into(),
            pane: ObservedPane {
                pane_id: "pane".into(),
                label: Some("Editor".into()),
                session: ObservedSession {
                    session_id: "session".into(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            }
            .into(),
            freshness: ObservationFreshness::Current.into(),
            binding_revision: Some("binding-revision".into()),
            ..Default::default()
        };
        let mut pending = current.clone();
        pending.pane = ObservedPane {
            session: Default::default(),
            ..pending.pane.as_option().unwrap().clone()
        }
        .into();
        pending.seating_issue = SeatingIssue {
            reason: SeatingIssueReason::IdentityPending.into(),
            recovery_action: SeatingRecoveryAction::InteractWithAgent.into(),
            ..Default::default()
        }
        .into();
        let mut window = pending.clone();
        window.pane = ObservedPane {
            window_id: Some("fresh-window".into()),
            ..window.pane.into_option().unwrap()
        }
        .into();
        window.seating_issue = Default::default();
        let view = ReadPickerViewResponse {
            panes: vec![window],
            ..Default::default()
        };
        assert!(matches!(
            target_by_label(&view, "Editor", false),
            Err(TargetSelectionError::IdentityPending)
        ));

        let explicit = target_by_label(&view, "Editor", true).unwrap();
        assert_eq!(explicit.window_id.as_deref(), Some("fresh-window"));
        assert_eq!(
            explicit.binding_revision.as_deref(),
            Some("binding-revision")
        );
        assert!(explicit.session_id.is_none());
        assert_eq!(unseated_targets(&view).count(), 1);

        let mut stale_pending = pending.clone();
        stale_pending.freshness = ObservationFreshness::Stale.into();
        let mut disconnected = pending.clone();
        disconnected.seating_issue = SeatingIssue {
            reason: SeatingIssueReason::SharedServerDisconnected.into(),
            ..Default::default()
        }
        .into();
        let stale = PickerPaneObservation {
            freshness: ObservationFreshness::Stale.into(),
            ..current.clone()
        };
        let mut missing_revision = current.clone();
        missing_revision.binding_revision = None;

        for (name, panes, expected) in [
            ("no match", vec![], "invalid"),
            (
                "duplicate before pending",
                vec![pending.clone(), current.clone()],
                "invalid",
            ),
            ("stale before pending", vec![stale_pending], "stale"),
            ("stale with revision", vec![stale.clone()], "stale"),
            (
                "shared server disconnected",
                vec![disconnected],
                "disconnected",
            ),
            (
                "pending before missing verified binding",
                vec![pending],
                "pending",
            ),
            (
                "current without revision",
                vec![missing_revision],
                "invalid",
            ),
        ] {
            let view = ReadPickerViewResponse {
                panes,
                ..Default::default()
            };
            let outcome = match target_by_label(&view, "Editor", false) {
                Err(TargetSelectionError::Invalid) => "invalid",
                Err(TargetSelectionError::IdentityPending) => "pending",
                Err(TargetSelectionError::Stale) => "stale",
                Err(TargetSelectionError::SharedServerDisconnected) => "disconnected",
                Ok(_) => "accepted",
            };
            assert_eq!(outcome, expected, "{name}");
        }

        let view = ReadPickerViewResponse {
            panes: vec![current],
            ..Default::default()
        };
        let target = target_by_label(&view, "Editor", false).unwrap();
        assert_eq!(target.node_id, "node");
        assert_eq!(target.pane_id, "pane");
        assert_eq!(target.session_id.as_deref(), Some("session"));
        assert_eq!(target.binding_revision.as_deref(), Some("binding-revision"));

        let stale_target = observed_target(&stale).unwrap();
        assert_eq!(stale_target.session_id.as_deref(), Some("session"));
        assert_eq!(stale_target.binding_revision, None);
    }
}
