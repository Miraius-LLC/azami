//! Presentation derived from existing picker evidence; never seating authority.

#[cfg(test)]
use azami_client::PickerPaneObservation;
use azami_client::{ObservationFreshness, SeatingIssue, SeatingIssueReason};
use azami_i18n::Language;
use serde::Serialize;

use crate::{catalog::cached_product_catalog, seating_target::identity_pending};

// Reuse the pane-list command in readiness hints.
const PANE_LIST_PATH: &str = "pane list";

pub(crate) fn pane_list_command(json: bool, help: bool) -> String {
    format!(
        "azami {}{PANE_LIST_PATH}{}",
        if json { "--json " } else { "" },
        if help { " --help" } else { "" }
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SeatingStatus {
    Ready,
    IdentityPending,
    SharedServerDisconnected,
    Stale,
    Unknown,
}

impl SeatingStatus {
    #[cfg(test)]
    fn classify(row: &PickerPaneObservation) -> Self {
        if row.freshness == ObservationFreshness::Stale {
            return Self::Stale;
        }
        if row.freshness != ObservationFreshness::Current {
            return Self::Unknown;
        }
        let Some(pane) = row.pane.as_option() else {
            return Self::Unknown;
        };
        let session = pane.session.as_option();
        if row
            .seating_issue
            .as_option()
            .is_some_and(shared_server_disconnected)
        {
            return Self::SharedServerDisconnected;
        }
        if session.is_none()
            && row.binding_revision.is_none()
            && row.seating_issue.as_option().is_some_and(identity_pending)
        {
            return Self::IdentityPending;
        }
        if session.is_some_and(|session| !session.session_id.is_empty())
            && row
                .binding_revision
                .as_deref()
                .is_some_and(|revision| !revision.is_empty())
            && row.seating_issue.as_option().is_none()
        {
            return Self::Ready;
        }
        Self::Unknown
    }

    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::IdentityPending => "identity_pending",
            Self::SharedServerDisconnected => "shared_server_disconnected",
            Self::Stale => "stale",
            Self::Unknown => "unknown",
        }
    }

    fn message_key(self) -> Option<&'static str> {
        match self {
            Self::Ready => None,
            Self::IdentityPending => Some("cli-error-seat-identity-pending"),
            Self::SharedServerDisconnected => Some("cli-pane-shared-server-disconnected"),
            Self::Stale => Some("cli-pane-seating-stale"),
            Self::Unknown => Some("cli-pane-seating-unknown"),
        }
    }
}

fn shared_server_disconnected(issue: &SeatingIssue) -> bool {
    issue.reason.as_known() == Some(SeatingIssueReason::SharedServerDisconnected)
}

#[derive(Serialize)]
pub(crate) struct Seating {
    pub status: SeatingStatus,
    pub guidance: Option<String>,
    pub next_commands: Vec<String>,
}

impl Seating {
    #[cfg(test)]
    pub(crate) fn from_observation(row: &PickerPaneObservation, language: Language) -> Self {
        Self::from_status(SeatingStatus::classify(row), language)
    }

    pub(crate) fn from_member(row: &azami_client::MemberPane, language: Language) -> Self {
        let status = if row.freshness == ObservationFreshness::Stale {
            SeatingStatus::Stale
        } else if row.freshness != ObservationFreshness::Current {
            SeatingStatus::Unknown
        } else if row
            .seating_issue
            .as_option()
            .is_some_and(shared_server_disconnected)
        {
            SeatingStatus::SharedServerDisconnected
        } else if row.eligible {
            SeatingStatus::Ready
        } else if row.seating_issue.as_option().is_some_and(identity_pending) {
            SeatingStatus::IdentityPending
        } else {
            SeatingStatus::Unknown
        };
        Self::from_status(status, language)
    }

    fn from_status(status: SeatingStatus, language: Language) -> Self {
        let guidance = status.message_key().map(|key| {
            let render = |language| cached_product_catalog(language)?.render(key, &[]).ok();
            render(language)
                .or_else(|| render(Language::English))
                .expect("bundled pane guidance")
        });
        Self {
            status,
            guidance,
            next_commands: match status {
                SeatingStatus::Ready => Vec::new(),
                SeatingStatus::SharedServerDisconnected => vec!["agy".into()],
                _ => vec![pane_list_command(false, false)],
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use azami_client::{
        ObservedPane, ObservedSession, SeatingIssue, SeatingIssueReason, SeatingRecoveryAction,
    };

    fn ready() -> PickerPaneObservation {
        PickerPaneObservation {
            node_id: "node".into(),
            pane: ObservedPane {
                pane_id: "pane".into(),
                session: ObservedSession {
                    session_id: "session".into(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            }
            .into(),
            freshness: ObservationFreshness::Current.into(),
            binding_revision: Some("revision".into()),
            ..Default::default()
        }
    }
    fn pending() -> PickerPaneObservation {
        let mut row = ready();
        row.pane.as_option_mut().unwrap().session = Default::default();
        row.binding_revision = None;
        row.seating_issue = SeatingIssue {
            reason: SeatingIssueReason::IdentityPending.into(),
            recovery_action: SeatingRecoveryAction::InteractWithAgent.into(),
            ..Default::default()
        }
        .into();
        row
    }

    #[test]
    fn disconnected_shared_receiver_gets_reopen_guidance() {
        let mut pane = azami_client::MemberPane {
            freshness: ObservationFreshness::Current.into(),
            seating_issue: SeatingIssue {
                reason: SeatingIssueReason::SharedServerDisconnected.into(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        let current = Seating::from_member(&pane, Language::English);
        assert_eq!(current.status, SeatingStatus::SharedServerDisconnected);
        assert_eq!(current.next_commands, ["agy"]);
        assert!(current.guidance.unwrap().contains("Reopen"));
        pane.freshness = ObservationFreshness::Stale.into();
        assert_eq!(
            Seating::from_member(&pane, Language::English).status,
            SeatingStatus::Stale
        );
    }

    #[test]
    fn classifies_only_consistent_current_evidence_and_refreshes_pending_to_ready() {
        let ready = ready();
        let pending = pending();
        assert_eq!(
            SeatingStatus::classify(&pending),
            SeatingStatus::IdentityPending
        );
        assert_eq!(SeatingStatus::classify(&ready), SeatingStatus::Ready);
        let mut cases = Vec::new();
        let mut row = ready.clone();
        row.binding_revision = None;
        cases.push(row);
        let mut row = ready.clone();
        row.binding_revision = Some(String::new());
        cases.push(row);
        let mut row = ready.clone();
        row.pane
            .as_option_mut()
            .unwrap()
            .session
            .as_option_mut()
            .unwrap()
            .session_id
            .clear();
        cases.push(row);
        let mut row = ready.clone();
        row.seating_issue = pending.seating_issue.clone();
        cases.push(row);
        let mut row = pending.clone();
        row.binding_revision = Some("inconsistent".into());
        cases.push(row);
        let mut row = pending.clone();
        row.seating_issue = Default::default();
        cases.push(row);
        let mut row = pending.clone();
        row.seating_issue.as_option_mut().unwrap().reason = 999.into();
        cases.push(row);
        let mut row = pending.clone();
        row.seating_issue.as_option_mut().unwrap().recovery_action = 999.into();
        cases.push(row);
        let mut row = ready.clone();
        row.freshness = ObservationFreshness::Unspecified.into();
        cases.push(row);
        let mut row = pending.clone();
        row.freshness = 999.into();
        cases.push(row);
        for row in cases {
            assert_eq!(
                SeatingStatus::classify(&row),
                SeatingStatus::Unknown,
                "{row:?}"
            );
            let guidance = Seating::from_observation(&row, Language::English);
            assert!(
                guidance
                    .guidance
                    .unwrap()
                    .contains("readiness and its reason cannot be determined")
            );
            assert_eq!(guidance.next_commands, [pane_list_command(false, false)]);
        }
        for mut row in [ready, pending] {
            row.freshness = ObservationFreshness::Stale.into();
            let guidance = Seating::from_observation(&row, Language::English);
            assert_eq!(guidance.status, SeatingStatus::Stale);
            assert!(!guidance.guidance.unwrap().contains("Complete one turn"));
        }
    }

    #[test]
    fn reuses_pending_guidance_and_keeps_commands_parseable_and_language_independent() {
        for language in [Language::English, Language::Japanese] {
            let guidance = Seating::from_observation(&pending(), language);
            assert_eq!(
                guidance.guidance.as_deref(),
                Some(
                    cached_product_catalog(language)
                        .unwrap()
                        .render("cli-error-seat-identity-pending", &[])
                        .unwrap()
                        .as_str()
                )
            );
            assert_eq!(guidance.next_commands, [pane_list_command(false, false)]);
            let ready = Seating::from_observation(&ready(), language);
            assert!(ready.guidance.is_none());
            assert!(ready.next_commands.is_empty());
        }
        for json in [false, true] {
            let command = pane_list_command(json, false);
            let cli =
                <crate::Cli as clap::Parser>::try_parse_from(command.split_whitespace()).unwrap();
            assert!(matches!(cli.command, crate::Command::Pane { .. }));
        }
    }
}
