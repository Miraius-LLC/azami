use std::os::unix::fs::PermissionsExt;

use azami_client::{ObservedPane, ObservedSession, PickerPaneObservation, SeatingIssue};

use super::*;

const FORMATION: &str = r#"
version = 1
id = "release-prep"
coordinator = "Lead"

[[roles]]
id = "Lead"

[[roles]]
id = "Verify"
"#;

fn pane(
    label: &str,
    readiness: ObservationFreshness,
    session: Option<&str>,
) -> PickerPaneObservation {
    PickerPaneObservation {
        node_id: "fixture-node".into(),
        pane: ObservedPane {
            pane_id: label.into(),
            label: Some(label.into()),
            session: session
                .map(|id| ObservedSession {
                    session_id: id.into(),
                    ..Default::default()
                })
                .into(),
            ..Default::default()
        }
        .into(),
        freshness: readiness.into(),
        binding_revision: session.map(|_| "fixture-revision".into()),
        seating_issue: SeatingIssue {
            reason: SeatingIssueReason::IdentityPending.into(),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    }
}

fn popup(root: &std::path::Path) -> Popup {
    let slot = Slot(root.join("state"));
    let mut popup = Popup::start(Some(slot), Ok(Settings::default()), None);
    popup.draft.formation = Some(FormationDefinition::from_toml(FORMATION).unwrap());
    popup.draft.name = "fixture-team".into();
    popup.panes = observations(ReadPickerViewResponse {
        panes: vec![
            pane(
                "Planning",
                ObservationFreshness::Current,
                Some("session-one"),
            ),
            pane("Review", ObservationFreshness::Current, Some("session-two")),
            pane("Shell", ObservationFreshness::Current, None),
            pane("Busy", ObservationFreshness::Stale, Some("session-old")),
            pane("Unknown", ObservationFreshness::Unspecified, None),
        ],
        ..Default::default()
    });
    popup
}

fn operator() -> Operator {
    Operator {
        origin: "http://127.0.0.1:7420".into(),
        id: "fixture-operator".into(),
    }
}

#[tokio::test]
async fn three_tabs_preserve_the_draft_without_saving_or_submitting() {
    let home = tempfile::tempdir().unwrap();
    let mut popup = popup(home.path());
    popup.key(KeyCode::Right).await;
    assert_eq!(
        popup.draft.choice(popup.panes[0].binding.as_ref().unwrap()),
        Some(0)
    );
    popup.key(KeyCode::Tab).await;
    assert_eq!(popup.tab.key(), "herdr-picker-tab-teams");
    popup.key(KeyCode::Tab).await;
    assert_eq!(popup.tab.key(), "herdr-picker-tab-settings");
    popup.key(KeyCode::BackTab).await;
    popup.key(KeyCode::BackTab).await;
    popup.key(KeyCode::Enter).await;
    assert_eq!(popup.review.as_ref().unwrap().seats[0].role, "Lead");
    let review = frame(&popup);
    assert!(!review.contains("C create Team"));
    popup.key(KeyCode::Char('c')).await;
    assert_eq!(popup.message, Some("herdr-picker-create-connect"));
    assert!(popup.review.is_some());
    assert!(matches!(popup.recovery, Recovery::Empty));
    assert!(!home.path().join("state").exists());
    assert!(popup.key(KeyCode::Esc).await);
    assert!(!popup.key(KeyCode::Esc).await);
}

fn frame(popup: &Popup) -> String {
    let catalog = product_catalog(Language::English).unwrap();
    let mut output = Vec::new();
    terminal::draw(&mut output, popup, &catalog, Language::English, 76, 26).unwrap();
    String::from_utf8(output).unwrap()
}

#[test]
fn list_and_review_distinguish_duplicate_pane_labels_across_nodes() {
    let home = tempfile::tempdir().unwrap();
    let mut popup = popup(home.path());
    let mut first = pane(
        "pane-01",
        ObservationFreshness::Current,
        Some("session-one"),
    );
    first.node_id = "node-east".into();
    first.pane = first
        .pane
        .as_option()
        .unwrap()
        .clone()
        .with_label("Editor")
        .into();
    let mut second = pane(
        "pane-01",
        ObservationFreshness::Current,
        Some("session-two"),
    );
    second.node_id = "node-west".into();
    second.pane = second
        .pane
        .as_option()
        .unwrap()
        .clone()
        .with_label("Editor")
        .into();
    popup.panes = observations(ReadPickerViewResponse {
        panes: vec![first, second],
        ..Default::default()
    });
    popup.draft.cycle(&popup.panes, true);
    popup.draft.focus = 1;
    popup.draft.cycle(&popup.panes, false);
    let list = frame(&popup);
    assert!(list.contains("Editor"));
    assert!(list.contains("#1  node-east / pane-01"));
    assert!(list.contains("#2  node-west / pane-01"));
    popup.begin_review();
    let review = frame(&popup);
    assert!(review.contains("Lead  →  Editor") && review.contains("Verify  →  Editor"));
    assert!(review.contains("#1  node-east / pane-01"));
    assert!(review.contains("#2  node-west / pane-01"));
    assert!(!review.contains("session-one") && !review.contains("fixture-revision"));
}

#[test]
fn teams_marks_available_but_stale_activity_as_stale() {
    use azami_client::{MemberStatusObservation, RunMemberOverview, RunMemberStatus};

    let home = tempfile::tempdir().unwrap();
    let mut popup = popup(home.path());
    popup.tab = Tab::Teams;
    popup.teams.rows.push(azami_client::ActiveTeam {
        team_id: "run:fixture".into(),
        team_name: Some("before-rename".into()),
        ..Default::default()
    });
    popup.teams.detail = Some(ReadRunStatusResponse {
        run_id: "run:fixture".into(),
        team_name: Some("current-name".into()),
        member_overview: RunMemberOverview {
            members: vec![RunMemberStatus {
                member_id: "member-1".into(),
                role_id: "Lead".into(),
                observation: MemberStatusObservation {
                    available: true,
                    continuity: "stale".into(),
                    activity: Some("old activity".into()),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            }],
            ..Default::default()
        }
        .into(),
        ..Default::default()
    });
    let rendered = frame(&popup);
    assert!(rendered.contains("before-rename  ·  run:fixture"));
    assert!(rendered.contains("current-name  ·  run:fixture"));
    assert!(rendered.contains("Lead  ·  member-1  ·  Stale"));
    assert!(!rendered.contains("old activity"));
}

#[test]
fn invalid_team_name_cannot_be_confirmed_and_legacy_storage_rejects_secrets() {
    let home = tempfile::tempdir().unwrap();
    let fake = ["eyJfixture", "example", "signature"].join(".");
    let mut popup = popup(home.path());
    popup.draft.cycle(&popup.panes, true);
    popup.draft.name = fake.clone();
    popup.begin_review();
    assert!(popup.review.is_none());
    assert_eq!(popup.message, Some("herdr-picker-name-invalid"));

    popup.draft.name = "fixture-team".into();
    for field in ["acceptance", "touching"] {
        let formation = popup.draft.formation.as_mut().unwrap();
        formation.task_defaults.acceptance.clear();
        formation.task_defaults.touching.clear();
        match field {
            "acceptance" => formation.task_defaults.acceptance.push(fake.clone()),
            "touching" => formation.task_defaults.touching.push(fake.clone()),
            _ => unreachable!(),
        }
        let input = popup.draft.review().unwrap();
        popup.review = Some(input.clone());
        popup.stage_create(|_| panic!("credential material reached preparation"));
        assert_eq!(popup.message, Some("herdr-picker-secret"));
        let pending = Pending::new(operator(), "fixture-command".into(), input);
        let slot = popup.slot.as_ref().unwrap();
        assert!(matches!(
            slot.save(&pending),
            Err(recovery::Error::ContainsSecret)
        ));
        assert!(!slot.0.exists());
    }
}

#[test]
fn stale_unavailable_and_pending_panes_cannot_hold_roles() {
    let home = tempfile::tempdir().unwrap();
    let mut popup = popup(home.path());
    assert!(matches!(popup.panes[2].state, PaneState::Pending));
    assert!(matches!(popup.panes[3].state, PaneState::Stale));
    assert!(matches!(popup.panes[4].state, PaneState::Unavailable));
    for index in 2..=4 {
        popup.draft.focus = index;
        popup.draft.cycle(&popup.panes, true);
    }
    assert!(popup.draft.placements.is_empty());
    for index in 0..=1 {
        popup.draft.focus = index;
        popup.draft.cycle(&popup.panes, true);
    }
    assert_eq!(popup.draft.review().unwrap_err(), DraftError::Conflict);
    popup.draft.cycle(&popup.panes, true);
    assert_eq!(popup.draft.review().unwrap().seats[1].role, "Verify");
    popup.panes[0].binding.as_mut().unwrap().revision = "replaced".into();
    assert!(popup.draft.reconcile(&popup.panes));
    assert_eq!(popup.draft.placements.len(), 1);
    assert_eq!(popup.draft.review().unwrap_err(), DraftError::Coordinator);
}

#[tokio::test]
async fn single_private_recovery_slot_survives_popup_and_formation_file_changes() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("formation.toml");
    fs::write(&path, FORMATION).unwrap();
    let mut first = popup(home.path());
    first.draft.path = path.to_string_lossy().into();
    assert!(first.draft.load());
    first.key(KeyCode::Right).await;
    first.begin_review();
    let original = first.review.clone().unwrap();
    first.stage_create(|_| Some((operator(), "fixture-command".into())));
    let Recovery::Pending(pending) = &first.recovery else {
        panic!("save must precede submission")
    };
    let slot = first.slot.as_ref().unwrap();
    assert_eq!(
        slot.0.metadata().unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert_eq!(
        fs::metadata(slot.0.join("pending-create.json"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    assert!(matches!(slot.save(pending), Err(recovery::Error::Occupied)));
    drop(first);
    fs::write(path, "edited after confirmation").unwrap();
    let mut reopened = popup(home.path());
    let Recovery::Pending(pending) = &reopened.recovery else {
        panic!("reopen must load pending create")
    };
    assert_eq!(pending.intent, original);
    assert_eq!(pending.command_id, "fixture-command");
    assert_eq!(
        pending.team_id,
        azami_client::start_run_id("fixture-command")
    );
    assert_eq!(pending.operator, operator());
    reopened.key(KeyCode::Enter).await;
    assert!(reopened.review.is_none());
    assert!(matches!(reopened.recovery, Recovery::Pending(_)));
}

#[test]
fn bad_recovery_location_or_authority_cannot_stage_a_create() {
    let home = tempfile::tempdir().unwrap();
    let mut popup = popup(home.path());
    popup.draft.cycle(&popup.panes, true);
    popup.begin_review();
    popup.stage_create(|_| {
        Some((
            Operator {
                origin: "https://user:secret@example.test".into(),
                id: "operator".into(),
            },
            "fixture".into(),
        ))
    });
    assert!(matches!(popup.recovery, Recovery::Empty));
    assert!(!home.path().join("state").exists());
    fs::write(home.path().join("state"), "not a directory").unwrap();
    popup.stage_create(|_| Some((operator(), "fixture".into())));
    assert_eq!(popup.message, Some("herdr-picker-save-error"));
    assert!(matches!(popup.recovery, Recovery::Empty));
    let reopened = Popup::start(
        Some(Slot(home.path().join("state"))),
        Ok(Settings::default()),
        None,
    );
    assert!(matches!(reopened.recovery, Recovery::Unreadable));
}

#[test]
fn localized_narrow_frames_show_safe_text_and_read_only_settings() {
    let home = tempfile::tempdir().unwrap();
    let mut popup = popup(home.path());
    popup.panes[0].label = "Planning\x1b]52;unsafe".into();
    for language in [Language::English, Language::Japanese] {
        let catalog = product_catalog(language).unwrap();
        let mut output = Vec::new();
        terminal::draw(&mut output, &popup, &catalog, language, 48, 20).unwrap();
        let rendered = String::from_utf8(output).unwrap();
        assert!(rendered.contains(&label(&catalog, "herdr-picker-tab-picker")));
        assert!(rendered.contains("Planning"));
        assert!(!rendered.contains("\x1b]52;"));
        assert!(!rendered.contains("session-one"));
    }
    popup.tab = Tab::Settings;
    let catalog = product_catalog(Language::English).unwrap();
    let mut output = Vec::new();
    terminal::draw(&mut output, &popup, &catalog, Language::English, 48, 20).unwrap();
    assert!(
        String::from_utf8(output)
            .unwrap()
            .contains("Effective settings")
    );
    assert!(!home.path().join("state").exists());
}
