use std::fs;

use azami_plugin_herdr::picker::panes::place_windows;

use azami_client::{ObservedPane, ObservedSession, PickerPaneObservation, SeatingIssue};

use super::*;
use crate::brand_logo::Style;

const FORMATION: &str = r#"
version = 1
id = "release-prep"
coordinator = "Lead"

[[roles]]
id = "Lead"

[[roles]]
id = "Verify"
"#;

#[test]
fn formation_fifo_is_rejected_without_replacing_the_draft() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("formation.toml");
    fs::write(&path, FORMATION).unwrap();
    let mut draft = Draft {
        path: path.to_string_lossy().into_owned(),
        ..Default::default()
    };
    draft.load().unwrap();
    fs::remove_file(&path).unwrap();
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(draft.load().unwrap_err().kind(), io::ErrorKind::InvalidData);
    assert_eq!(draft.source, FORMATION);
}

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

fn popup() -> Popup {
    let mut popup = Popup::start(Ok(Settings::default()));
    popup.client = OnceCell::from(Err("herdr-picker-node-missing"));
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

#[test]
fn picker_can_select_a_native_claude_binding_without_a_herdr_session() {
    let session = r#"["herdr:claude","claude","native-session"]"#;
    let observed = observations(ReadPickerViewResponse {
        panes: vec![pane("Review", ObservationFreshness::Current, Some(session))],
        ..Default::default()
    });
    let mut windows = vec![PickerWindow {
        id: "raw-adapter".into(),
        name: "Native Claude".into(),
        group: String::new(),
        group_id: "tab".into(),
        nearby: true,
        activity: Activity::Idle,
        agent: None,
        session: Some(azami_plugin::SessionId("adapter-session".into())),
        window_id: None,
        repo_unverified: false,
    }];
    let mut mapping = azami_worker::target_resolution::Target {
        source: "raw-adapter".into(),
        source_session: Some("adapter-session".into()),
        source_window: None,
        target: "Review".into(),
        session: Some(session.into()),
        window: None,
    };
    let mut stale = windows.clone();
    mapping.source_session = Some("old-session".into());
    adopt_window_targets(&mut stale, std::slice::from_ref(&mapping));
    let stale = place_windows(
        stale,
        observed.clone(),
        Some("fixture-node"),
        Some("Review"),
    );
    assert!(stale[0].binding.is_none());

    mapping.source_session = Some("adapter-session".into());
    adopt_window_targets(&mut windows, &[mapping]);
    let panes = place_windows(windows, observed, Some("fixture-node"), Some("Review"));
    assert!(panes[0].source);
    let mut popup = popup();
    popup.draft.cycle(&panes, true);
    let intent = popup.draft.review().unwrap();
    assert_eq!(intent.seats[0].binding.session, session);
}

#[tokio::test]
async fn three_tabs_preserve_the_draft_without_submitting() {
    let mut popup = popup();
    popup.key(KeyCode::Char('e')).await;
    assert_eq!(
        popup.draft.choice(popup.panes[0].binding.as_ref().unwrap()),
        Some(0)
    );
    popup.key(KeyCode::Char('E')).await;
    assert_eq!(
        popup.draft.choice(popup.panes[0].binding.as_ref().unwrap()),
        None
    );
    popup.key(KeyCode::Char('e')).await;
    popup.key(KeyCode::Right).await;
    assert!(popup.tab == Tab::Teams);
    popup.key(KeyCode::Tab).await;
    assert!(popup.tab == Tab::Settings);
    popup.key(KeyCode::Left).await;
    assert!(popup.tab == Tab::Teams);
    popup.key(KeyCode::BackTab).await;
    assert!(popup.tab == Tab::Picker);
    popup.key(KeyCode::Enter).await;
    assert_eq!(popup.review.as_ref().unwrap().seats[0].role, "Lead");
    let review = frame(&popup);
    assert!(!review.contains("c create Team"));
    popup.key(KeyCode::Char('c')).await;
    assert_eq!(popup.message, Some("herdr-picker-create-connect"));
    assert!(popup.review.is_some());
    assert!(popup.key(KeyCode::Char('q')).await);
    assert!(popup.review.is_none());
    assert!(!popup.key(KeyCode::Char('Q')).await);
    assert!(!popup.key(KeyCode::Esc).await);
}

#[tokio::test]
async fn text_fields_keep_q_and_ignore_tab_arrows() {
    for field in [Edit::Name, Edit::File, Edit::NewRole] {
        let mut popup = popup();
        popup.edit = Some(Editing {
            field,
            value: String::new(),
        });
        for key in [KeyCode::Char('q'), KeyCode::Left, KeyCode::Right] {
            assert!(popup.key(key).await);
        }
        assert!(popup.tab == Tab::Picker);
        assert_eq!(popup.edit.as_ref().unwrap().value, "q");
        assert!(popup.key(KeyCode::Esc).await);
        assert!(popup.edit.is_none());
    }
}

#[tokio::test]
async fn leaving_picker_drops_the_pending_read_and_reopens_it_on_return() {
    let mut popup = popup();
    popup.read_panes();
    assert!(popup.key(KeyCode::Tab).await);
    assert_eq!(popup.tab.key(), "herdr-picker-tab-teams");
    assert!(popup.pane_load.is_none());
    assert!(popup.key(KeyCode::BackTab).await);
    assert!(popup.pane_load.is_some());
}

#[test]
fn refresh_failure_takes_precedence_when_a_selected_row_is_missing() {
    let mut popup = popup();
    popup.draft.cycle(&popup.panes, true);
    popup.update_panes(PaneUpdate::Finished(Some("herdr-picker-herdr-unavailable")));
    let shown = frame(&popup);
    assert!(
        shown.contains("Could not read the Herdr window list"),
        "{shown}"
    );
    assert!(!shown.contains("A selected binding changed."), "{shown}");
}

#[test]
fn unread_team_roles_keep_the_windows_visible_after_the_deadline() {
    let mut popup = popup();
    popup.read_panes();
    let loading = frame(&popup);
    assert!(loading.contains("Planning") && loading.contains("Loading"));

    popup.pane_load = None;
    popup.pane_message = Some(READ_TIMEOUT);
    let timed_out = frame(&popup);
    assert!(timed_out.contains("Planning") && timed_out.contains("Could not read"));
    assert!(!timed_out.contains("Loading"));
}

fn frame(popup: &Popup) -> String {
    let catalog = product_catalog(Language::English).unwrap();
    let mut output = Vec::new();
    terminal::draw(
        &mut output,
        popup,
        &catalog,
        Language::English,
        76,
        26,
        Style::PLAIN,
    )
    .unwrap();
    String::from_utf8(output).unwrap()
}

#[test]
fn list_hides_identifiers_and_review_distinguishes_duplicate_pane_labels() {
    let mut popup = popup();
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
    assert!(list.contains("#1") && list.contains("#2"));
    assert_eq!(list.matches("Editor").count(), 2);
    assert!(
        !list.contains("node-east") && !list.contains("node-west") && !list.contains("pane-01")
    );
    popup.begin_review();
    let review = frame(&popup);
    assert!(review.contains("#1  Lead  →  Editor") && review.contains("#2  Verify  →  Editor"));
    assert!(review.contains("node-east / pane-01") && review.contains("node-west / pane-01"));
    assert!(!review.contains("session-one") && !review.contains("fixture-revision"));
}

#[test]
fn teams_marks_available_but_stale_activity_as_stale() {
    use azami_client::{MemberStatusObservation, RunMemberOverview, RunMemberStatus};

    let mut popup = popup();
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
    assert!(rendered.contains("before-rename"));
    assert!(rendered.contains("current-name"));
    assert!(rendered.contains("Lead") && rendered.contains("Stale"));
    assert!(!rendered.contains("old activity"));
}

#[tokio::test]
async fn clearing_the_definition_keeps_the_team_name() {
    let mut popup = popup();
    popup.draft.path = "formation.toml".into();
    popup.draft.source = FORMATION.into();
    popup.draft.name = "demo".into();
    popup.draft.cycle(&popup.panes, true);

    popup.key(KeyCode::Char('f')).await;
    let edit = popup.edit.as_mut().unwrap();
    assert!(matches!(edit.field, Edit::File));
    assert_eq!(edit.value, "formation.toml");
    edit.value.clear();
    popup.key(KeyCode::Enter).await;
    assert!(popup.draft.formation.is_none());
    assert!(popup.draft.path.is_empty());
    assert!(popup.draft.source.is_empty());
    assert!(popup.draft.placements.is_empty());
    assert_eq!(popup.draft.name, "demo");
}

#[test]
fn invalid_team_name_cannot_be_confirmed() {
    let mut popup = popup();
    popup.draft.cycle(&popup.panes, true);
    popup.draft.name = "Invalid Team Name".into();
    popup.begin_review();
    assert!(popup.review.is_none());
    assert_eq!(popup.message, Some("herdr-picker-name-invalid"));
}

#[test]
fn stale_unavailable_and_pending_panes_cannot_hold_roles() {
    let mut popup = popup();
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

#[test]
fn the_picker_keeps_the_window_identity_for_a_pending_seat() {
    let mut pending = pane("Fresh", ObservationFreshness::Current, None);
    pending.pane.get_or_insert_default().window_id = Some("window".into());
    pending.binding_revision = Some("window-revision".into());
    let panes = observations(ReadPickerViewResponse {
        panes: vec![pending],
        ..Default::default()
    });
    assert!(matches!(panes[0].state, PaneState::Pending));
    let binding = panes[0].binding.as_ref().unwrap();
    assert_eq!(binding.window_id.as_deref(), Some("window"));
    assert!(binding.session.is_empty());
    assert_eq!(binding.revision, "window-revision");
}

#[tokio::test]
async fn the_popup_uses_the_braille_mark_only_when_there_is_room() {
    let mut popup = popup();
    let catalog = product_catalog(Language::English).unwrap();
    let draw = |popup: &Popup, width, height| {
        let mut bytes = Vec::new();
        terminal::draw(
            &mut bytes,
            popup,
            &catalog,
            Language::English,
            width,
            height,
            Style::PLAIN,
        )
        .unwrap();
        String::from_utf8(bytes).unwrap()
    };
    let long = draw(&popup, 48, 24);
    let flower = "⠻⣄⢹⡏⣠⠟  Azami";
    assert!(long.contains(flower));
    assert!(
        long.find(flower).unwrap()
            < long
                .find(&label(&catalog, "herdr-picker-tab-picker"))
                .unwrap()
    );
    for compact in [draw(&popup, 16, 24), draw(&popup, 48, 19)] {
        assert!(compact.contains("Azami"));
        assert!(!compact.contains('⣿'));
    }

    popup.key(KeyCode::Char('e')).await;
    popup.key(KeyCode::Enter).await;
    assert!(popup.review.is_some());
    let review = draw(&popup, 48, 15);
    assert!(review.contains("Azami"));
    assert!(review.contains("Lead") && review.contains("Verify"));
    assert!(!review.contains('⣿'));
}

#[test]
fn localized_narrow_frames_show_safe_text_and_read_only_settings() {
    let mut popup = popup();
    popup.panes[0].label = "Planning\x1b]52;unsafe".into();
    for language in [Language::English, Language::Japanese] {
        let catalog = product_catalog(language).unwrap();
        let mut output = Vec::new();
        terminal::draw(
            &mut output,
            &popup,
            &catalog,
            language,
            48,
            20,
            Style::PLAIN,
        )
        .unwrap();
        let rendered = String::from_utf8(output).unwrap();
        assert!(rendered.contains(&label(&catalog, "herdr-picker-tab-picker")));
        assert!(rendered.contains("Planning"));
        assert!(!rendered.contains("\x1b]52;"));
        assert!(!rendered.contains("session-one"));
    }
    popup.tab = Tab::Settings;
    let catalog = product_catalog(Language::English).unwrap();
    let mut output = Vec::new();
    terminal::draw(
        &mut output,
        &popup,
        &catalog,
        Language::English,
        48,
        20,
        Style::PLAIN,
    )
    .unwrap();
    assert!(
        String::from_utf8(output)
            .unwrap()
            .contains("Connection and display")
    );
}

#[test]
fn settings_show_the_configured_launch_keys_and_localized_setup() {
    let mut popup = popup();
    popup.tab = Tab::Settings;
    popup.open_shortcuts = Some(vec!["prefix+f".into(), "ctrl+alt+f".into()]);
    for (language, name) in [
        (Language::Japanese, "日本語"),
        (Language::English, "English"),
    ] {
        let mut output = Vec::new();
        let catalog = product_catalog(language).unwrap();
        terminal::draw(
            &mut output,
            &popup,
            &catalog,
            language,
            100,
            30,
            Style::PLAIN,
        )
        .unwrap();
        let rendered = String::from_utf8(output).unwrap();
        assert!(rendered.contains(name));
        assert!(rendered.contains("azami node add SERVER"));
        assert!(rendered.contains("prefix+f, ctrl+alt+f"));
        assert!(rendered.contains(&label(&catalog, "herdr-picker-shortcut-set")));
        assert!(rendered.contains("azami config show"));
        assert!(!rendered.contains("herdr plugin action invoke"));
    }
}

#[tokio::test]
async fn node_setup_guidance_precedes_details_in_a_short_popup() {
    let mut popup = popup();
    let settings = popup.settings.as_mut().unwrap();
    settings.endpoint = Some(format!("https://{}.example", "long".repeat(35)));
    let catalog = product_catalog(Language::English).unwrap();
    for (failure, settings_readable, expected) in [
        (Failure::MissingFormationServerOrigin, true, "server_url"),
        (
            Failure::WorkerEnrollmentMissing,
            true,
            "azami node add SERVER",
        ),
        (
            Failure::InvalidConfiguration {
                diagnostic: "private fixture".into(),
            },
            true,
            "keyring",
        ),
        (
            Failure::InvalidConfiguration {
                diagnostic: "private fixture".into(),
            },
            false,
            "azami config show",
        ),
    ] {
        let message = node_setup_message(failure, settings_readable);
        popup.client = OnceCell::from(Err(message));
        popup.read_teams(false);
        assert!(popup.team_load.is_none());
        assert_eq!(popup.message, Some(message));
        popup.tab = Tab::Teams;
        assert!(frame(&popup).contains(expected));
        popup.message = None;
        popup.tab = Tab::Settings;
        let mut output = Vec::new();
        terminal::draw(
            &mut output,
            &popup,
            &catalog,
            Language::English,
            34,
            11,
            Style::PLAIN,
        )
        .unwrap();
        let rendered = String::from_utf8(output).unwrap();
        assert!(rendered.contains(expected), "{rendered}");
        assert!(!rendered.contains("private fixture"));
        if expected != "azami node add SERVER" {
            assert!(!rendered.contains("azami node add SERVER"));
        }
    }
}

#[tokio::test]
async fn specific_pane_failures_replace_the_generic_empty_message() {
    let mut popup = popup();
    popup.panes.clear();
    assert!(frame(&popup).contains("No pane observations to display"));
    for (key, expected) in [
        ("herdr-picker-create-connection", "azami node show"),
        (
            "herdr-picker-source-unavailable",
            "This window is unavailable for Team creation.",
        ),
    ] {
        popup.pane_message = Some(key);
        popup.key(KeyCode::Up).await;
        let shown = frame(&popup);
        assert!(shown.contains(expected), "{shown}");
        assert!(
            !shown.contains("No pane observations to display"),
            "{shown}"
        );
    }
}

#[test]
fn settings_prefers_one_line_mark_when_the_full_mark_would_hide_help() {
    let mut popup = popup();
    popup.tab = Tab::Settings;
    popup.open_shortcuts = Some(Vec::new());
    let settings = popup.settings.as_mut().unwrap();
    settings.endpoint = Some(format!("https://{}.example.invalid", "long.".repeat(43)));
    settings.endpoint_source = Some("the selected profile ".repeat(6));
    let catalog = product_catalog(Language::English).unwrap();
    let mut narrow = Vec::new();
    terminal::draw(
        &mut narrow,
        &popup,
        &catalog,
        Language::English,
        68,
        20,
        Style::PLAIN,
    )
    .unwrap();
    let narrow = String::from_utf8(narrow).unwrap();
    let mut wide = Vec::new();
    terminal::draw(
        &mut wide,
        &popup,
        &catalog,
        Language::English,
        68,
        30,
        Style::PLAIN,
    )
    .unwrap();
    let wide = String::from_utf8(wide).unwrap();
    assert!(wide.contains('⢹'), "{wide}");

    assert!(narrow.contains("Open without a binding"), "{narrow}");
    assert!(narrow.contains("To add a shortcut"), "{narrow}");
}

#[tokio::test]
async fn switching_place_hides_other_windows_and_never_joins_a_remote_pane_to_a_local_row() {
    let mut popup = popup();
    let mut remote = pane(
        "Planning",
        ObservationFreshness::Current,
        Some("remote-session"),
    );
    remote.node_id = "remote-node".into();
    let mut observed = observations(ReadPickerViewResponse {
        panes: vec![remote],
        ..Default::default()
    });
    observed[0].label = "Remote planning".into();
    popup.panes = place_windows(
        vec![
            PickerWindow {
                id: "Planning".into(),
                name: "Local planning".into(),
                group: "Planning tab".into(),
                group_id: "tab-1".into(),
                nearby: true,
                activity: Activity::Idle,
                agent: None,
                session: None,
                window_id: None,
                repo_unverified: false,
            },
            PickerWindow {
                id: "Foreign".into(),
                name: "Other repo".into(),
                group: "Build tab".into(),
                group_id: "tab-2".into(),
                nearby: false,
                activity: Activity::Blocked,
                agent: None,
                session: None,
                window_id: None,
                repo_unverified: false,
            },
        ],
        observed,
        Some("fixture-node"),
        Some("Planning"),
    );
    popup.focus_place();
    let nearby = frame(&popup);
    assert!(
        nearby.contains("Planning tab")
            && nearby.contains("idle")
            && nearby.contains("Local planning")
    );
    assert!(!nearby.contains("Remote planning") && !nearby.contains("Other repo"));
    assert!(popup.panes[popup.draft.focus].binding.is_none());
    popup.key(KeyCode::Char('L')).await;
    let elsewhere = frame(&popup);
    assert!(elsewhere.contains("Human approval") && elsewhere.contains("Other repo"));
    assert!(!frame(&popup).contains("Local planning"));
    popup.key(KeyCode::Char('L')).await;
    assert!(frame(&popup).contains("Remote planning"));
    assert!(popup.panes[popup.draft.focus].binding.is_some());
}
