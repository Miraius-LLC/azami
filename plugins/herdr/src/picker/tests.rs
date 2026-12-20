use super::*;
use azami_plugin::picker::{Context, Member, PaneView, PickerFuture, Placement, TeamPage};

#[derive(Default)]
struct Fixture {
    submit: bool,
    submitted: usize,
    looked_up: usize,
}

impl Host for Fixture {
    fn context(&self) -> Context {
        Context {
            settings: Some(Settings::default()),
            teams_error: Some("herdr-picker-operator-missing"),
        }
    }

    fn panes(&mut self, _: String) -> PickerFuture<'_, PaneView> {
        unreachable!()
    }

    fn teams(&mut self, _: String) -> PickerFuture<'_, Result<TeamPage, &'static str>> {
        unreachable!()
    }

    fn team(&self, _: String) -> PickerFuture<'_, Result<TeamDetail, &'static str>> {
        unreachable!()
    }

    fn formation(&self, _: &str, _: &str) -> Option<(Formation, bool)> {
        unreachable!()
    }

    fn preview(
        &mut self,
        name: &str,
        _: &str,
        seats: &[(Target, usize)],
    ) -> Result<Review, &'static str> {
        let roles = ["Lead", "Verify"];
        Ok(Review {
            name: name.into(),
            seats: seats
                .iter()
                .map(|(target, role)| Placement {
                    role: roles[*role].into(),
                    binding: target.clone(),
                })
                .collect(),
        })
    }

    fn apply(&mut self) -> PickerFuture<'_, Result<Outcome, &'static str>> {
        assert!(self.submit);
        self.submitted += 1;
        Box::pin(async {
            Ok(Outcome::Unknown {
                team_id: "run:original".into(),
            })
        })
    }

    fn lookup(&mut self) -> PickerFuture<'_, Option<Team>> {
        assert_eq!(self.submitted, 1);
        self.looked_up += 1;
        Box::pin(async {
            Some(Team {
                id: "run:original".into(),
                name: Some("fixture-team".into()),
            })
        })
    }
}

fn pane(node: &str, id: &str, label: &str, state: PaneState) -> Pane {
    Pane {
        node: node.into(),
        id: id.into(),
        label: label.into(),
        state,
        binding: matches!(state, PaneState::Ready).then(|| Target {
            node: node.into(),
            pane: id.into(),
            revision: "fixture-revision".into(),
        }),
        source: false,
    }
}

fn popup() -> Popup {
    let mut popup = Popup::start(Fixture::default().context());
    popup.draft.formation = Some(Formation {
        roles: vec!["Lead".into(), "Verify".into()],
        coordinator: "Lead".into(),
    });
    popup.draft.name = "fixture-team".into();
    popup.panes = vec![
        pane("node-east", "pane-01", "Editor", PaneState::Ready),
        pane("node-west", "pane-01", "Editor", PaneState::Ready),
        pane("node-west", "pane-02", "Shell", PaneState::Pending),
        pane("node-west", "pane-03", "Busy", PaneState::Stale),
        pane("node-west", "pane-04", "Unknown", PaneState::Unavailable),
    ];
    popup
}

fn draw(popup: &Popup, language: &str, width: u16, height: u16) -> String {
    let labels = if language == "ja" {
        include_str!("../../../../locales/ja.ftl")
    } else {
        include_str!("../../../../locales/en.ftl")
    };
    let label = |key: &str| {
        labels
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(" = ")?;
                (name == key).then(|| value.to_owned())
            })
            .unwrap_or_else(|| key.to_owned())
    };
    fn plain(value: &str) -> String {
        value
            .chars()
            .map(|ch| if ch.is_control() { '�' } else { ch })
            .collect()
    }
    let mut bytes = Vec::new();
    terminal::draw(
        &mut bytes,
        popup,
        &Display {
            label: &label,
            language_label: if language == "ja" {
                "herdr-picker-language-ja"
            } else {
                "herdr-picker-language-en"
            },
            logo_rows: 5,
            logo: &|cols, rows| {
                if cols >= 30 && rows >= 5 {
                    vec!["⠒⠶⣿⣿⠶⠒  Azami".into(); 5]
                } else {
                    vec!["Azami".into()]
                }
            },
            clip: |value, width| plain(value).chars().take(usize::from(width)).collect(),
            plain,
            wrap: |value, width| {
                let mut lines = Vec::new();
                let mut line = String::new();
                for word in value.split_whitespace() {
                    if !line.is_empty()
                        && line.chars().count() + 1 + word.chars().count() > usize::from(width)
                    {
                        lines.push(std::mem::take(&mut line));
                    }
                    if !line.is_empty() {
                        line.push(' ');
                    }
                    line.push_str(word);
                    while line.chars().count() > usize::from(width) && width > 0 {
                        let end = line.char_indices().nth(usize::from(width)).unwrap().0;
                        lines.push(line[..end].to_owned());
                        line = line[end..].to_owned();
                    }
                }
                lines.push(line);
                lines
            },
        },
        width,
        height,
    )
    .unwrap();
    String::from_utf8(bytes).unwrap()
}

#[tokio::test]
async fn three_tabs_preserve_the_draft_without_submitting() {
    let mut popup = popup();
    let mut host = Fixture::default();
    popup.key(&mut host, KeyCode::Right).await;
    assert_eq!(
        popup.draft.choice(popup.panes[0].binding.as_ref().unwrap()),
        Some(0)
    );
    for expected in [Tab::Teams, Tab::Settings, Tab::Picker] {
        popup.key(&mut host, KeyCode::Tab).await;
        assert!(popup.tab == expected);
    }
    popup.key(&mut host, KeyCode::Enter).await;
    assert_eq!(popup.review.as_ref().unwrap().seats[0].role, "Lead");
    assert!(!draw(&popup, "en", 76, 26).contains("C create Team"));
    popup.key(&mut host, KeyCode::Char('c')).await;
    assert_eq!(popup.message, Some("herdr-picker-create-connect"));
    assert!(popup.review.is_some());
    assert!(popup.key(&mut host, KeyCode::Esc).await);
    assert!(!popup.key(&mut host, KeyCode::Esc).await);
}

#[test]
fn list_and_review_distinguish_duplicate_pane_labels_across_nodes() {
    let mut popup = popup();
    popup.draft.cycle(&popup.panes, true);
    popup.draft.focus = 1;
    popup.draft.cycle(&popup.panes, false);
    let list = draw(&popup, "en", 76, 26);
    assert!(list.contains("Editor"));
    assert!(list.contains("#1  node-east / pane-01"));
    assert!(list.contains("#2  node-west / pane-01"));
    popup.begin_review(&mut Fixture::default());
    let review = draw(&popup, "en", 76, 26);
    assert!(review.contains("Lead  →  Editor") && review.contains("Verify  →  Editor"));
    assert!(review.contains("#1  node-east / pane-01"));
    assert!(review.contains("#2  node-west / pane-01"));
    assert!(!review.contains("fixture-revision"));
}

#[test]
fn teams_marks_stale_activity_and_displays_the_current_name() {
    let mut popup = popup();
    popup.tab = Tab::Teams;
    popup.teams.rows.push(Team {
        id: "run:fixture".into(),
        name: Some("before-rename".into()),
    });
    popup.teams.detail = Some(TeamDetail {
        team: Team {
            id: "run:fixture".into(),
            name: Some("current-name".into()),
        },
        members: vec![Member {
            role: "Lead".into(),
            id: "member-1".into(),
            activity: Activity::Stale,
        }],
        vacant_roles: Vec::new(),
    });
    let rendered = draw(&popup, "en", 76, 26);
    assert!(rendered.contains("before-rename  ·  run:fixture"));
    assert!(rendered.contains("current-name  ·  run:fixture"));
    assert!(rendered.contains("Lead  ·  member-1  ·  Stale"));
}

#[test]
fn pending_stale_and_unavailable_rows_cannot_hold_roles() {
    let mut popup = popup();
    for index in 2..=4 {
        popup.draft.focus = index;
        popup.draft.cycle(&popup.panes, true);
    }
    assert!(popup.draft.placements.is_empty());
    popup.draft.focus = 0;
    popup.draft.cycle(&popup.panes, true);
    popup.panes[0].binding.as_mut().unwrap().revision = "replaced".into();
    assert!(popup.draft.reconcile(&popup.panes));
    assert!(popup.draft.placements.is_empty());
}

#[test]
fn frames_preserve_language_shortcuts_and_terminal_safety() {
    let mut popup = popup();
    popup.panes[0].label = "Editor\x1b]52;unsafe".into();
    for (language, name) in [("en", "English"), ("ja", "日本語")] {
        let rendered = draw(&popup, language, 48, 20);
        assert!(rendered.contains("Editor"));
        assert!(!rendered.contains("\x1b]52;"));
        popup.tab = Tab::Settings;
        popup.open_shortcuts = configured_open_shortcuts(
            r#"
[[keys.command]]
type = "plugin_action"
command = "other.open"
key = "prefix+x"
[[keys.command]]
type = "plugin_action"
command = "azami.open"
key = ["prefix+f", "ctrl+alt+f", "prefix+f"]
"#,
        );
        let settings = draw(&popup, language, 100, 30);
        assert!(settings.contains(name));
        assert!(settings.contains("azami login SERVER"));
        assert!(settings.contains("prefix+f, ctrl+alt+f"));
        assert!(!settings.contains("herdr plugin action invoke"));
        popup.tab = Tab::Picker;
    }
    assert_eq!(configured_open_shortcuts("[keys]"), Some(Vec::new()));
    assert_eq!(configured_open_shortcuts("[keys"), None);
}

#[test]
fn the_popup_uses_the_full_logo_only_when_it_fits() {
    let mut popup = popup();
    let full = draw(&popup, "en", 48, 24);
    let flower = "⠒⠶⣿⣿⠶⠒  Azami";
    assert!(full.find(flower).unwrap() < full.find("Picker").unwrap());
    for compact in [draw(&popup, "en", 16, 24), draw(&popup, "en", 48, 19)] {
        assert!(compact.contains("Azami"));
        assert!(!compact.contains('⣿'));
    }
    popup.draft.cycle(&popup.panes, true);
    popup.begin_review(&mut Fixture::default());
    let frame = draw(&popup, "en", 48, 15);
    assert!(frame.contains("Azami") && frame.contains("Lead") && frame.contains("Verify"));
    assert!(!frame.contains('⣿'));
}

#[test]
fn settings_and_specific_pane_failures_keep_their_guidance() {
    let mut popup = popup();
    popup.panes.clear();
    assert!(draw(&popup, "en", 76, 26).contains("No pane observations to display"));
    for (key, expected) in [
        ("herdr-picker-create-connection", "azami worker status"),
        (
            "herdr-picker-source-occupied",
            "The launching window already has a seat.",
        ),
    ] {
        popup.pane_message = Some(key);
        let rendered = draw(&popup, "en", 76, 26);
        assert!(rendered.contains(expected), "{rendered}");
        assert!(!rendered.contains("No pane observations to display"));
    }
    popup.tab = Tab::Settings;
    popup.settings.as_mut().unwrap().endpoint =
        Some(format!("https://{}.example", "long.".repeat(35)));
    popup.settings.as_mut().unwrap().endpoint_source = Some("the selected profile ".repeat(6));
    let narrow = draw(&popup, "en", 68, 20);
    let wide = draw(&popup, "en", 68, 30);
    assert!(wide.contains('⣿'), "{wide}");
    assert!(!narrow.contains('⣿'), "{narrow}");
    assert!(narrow.contains("Open without a binding"), "{narrow}");
    assert!(narrow.contains("To add a shortcut"), "{narrow}");
    for (message, expected) in [
        ("herdr-picker-endpoint-help", "server_url"),
        ("herdr-picker-operator-missing", "azami login SERVER"),
        ("herdr-picker-operator-unreadable", "keyring"),
        ("herdr-picker-settings-error", "azami config explain"),
    ] {
        popup.teams_error = Some(message);
        let rendered = draw(&popup, "en", 34, 11);
        assert!(rendered.contains(expected), "{rendered}");
        if expected != "azami login SERVER" {
            assert!(!rendered.contains("azami login SERVER"));
        }
    }
}
#[test]
fn reads_only_small_regular_herdr_configs_and_accepts_a_bom() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.toml");
    assert_eq!(read_open_shortcuts(&path), Some(Vec::new()));
    fs::write(
        &path,
        "\u{feff}[[keys.command]]\nkey = 'prefix+f'\ntype = 'plugin_action'\ncommand = 'azami.open'",
    )
    .unwrap();
    assert_eq!(read_open_shortcuts(&path).unwrap(), ["prefix+f"]);
    fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(HERDR_CONFIG_LIMIT + 1)
        .unwrap();
    assert_eq!(read_open_shortcuts(&path), None);
    assert_eq!(read_open_shortcuts(directory.path()), None);

    let fifo = directory.path().join("fifo");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(read_open_shortcuts(&fifo), None);
}

#[tokio::test]
async fn unknown_creation_looks_up_the_reviewed_command_without_submitting_again() {
    let mut popup = popup();
    let mut host = Fixture {
        submit: true,
        ..Default::default()
    };
    popup.enrolled = true;
    popup.key(&mut host, KeyCode::Right).await;
    popup.key(&mut host, KeyCode::Enter).await;
    assert_eq!(host.submitted, 0);
    popup.key(&mut host, KeyCode::Char('c')).await;
    assert!(draw(&popup, "en", 76, 26).contains("run:original"));
    popup.key(&mut host, KeyCode::Char('c')).await;
    assert_eq!(host.submitted, 1);
    assert_eq!(host.looked_up, 0);
    popup.key(&mut host, KeyCode::Enter).await;
    assert_eq!(host.submitted, 1);
    assert_eq!(host.looked_up, 1);
    assert!(matches!(popup.outcome, Some(Outcome::Created(team)) if team.id == "run:original"));
}
