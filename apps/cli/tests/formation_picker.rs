use azami_cli::formation_picker::{
    Input, Outcome, Pane, PaneTarget, Picker, PickerClient, PickerText, Plan, Run, View,
};
use azami_client::{ObservationFreshness, SeatingIssue, SeatingIssueReason, SeatingRecoveryAction};
use azami_i18n::Language;
use thiserror::Error;

struct Fixture {
    view: View,
    submitted: Vec<Plan>,
    fail_apply: bool,
}

#[derive(Debug, Error)]
#[error("the fixture lost the response")]
struct LostResponse;

impl PickerClient for Fixture {
    type Error = LostResponse;

    fn apply(&mut self, plan: Plan) -> Result<(), Self::Error> {
        self.submitted.push(plan);
        if self.fail_apply {
            Err(LostResponse)
        } else {
            Ok(())
        }
    }
}

fn open_fixture(
    client: &mut Fixture,
) -> Result<Picker<'_, Fixture>, azami_cli::formation_picker::OpenError> {
    let view = client.view.clone();
    Picker::open(client, view)
}

fn fixture(run: Run, roles: [Option<usize>; 2]) -> Fixture {
    Fixture {
        view: View {
            added_role_ids: Vec::new(),
            run,
            roles: vec!["Lead".into(), "Implementer".into()],
            panes: ["Editor", "Tests"]
                .into_iter()
                .enumerate()
                .map(|(index, label)| Pane {
                    target: PaneTarget {
                        node_id: "internal-node".into(),
                        pane_id: format!("internal-pane-{index}"),
                        session_id: None,
                        window_id: None,
                        binding_revision: None,
                    },
                    label: label.into(),
                    freshness: ObservationFreshness::Unspecified,
                    agent_runtime_id: None,
                    activity: None,
                    role: roles[index],
                    seating_issue: None,
                })
                .collect(),
            seating_plan_revision: None,
        },
        submitted: Vec::new(),
        fail_apply: false,
    }
}

#[test]
fn cycles_in_formation_order_and_only_enter_applies() {
    let mut client = fixture(
        Run::New {
            formation: "Release".into(),
        },
        [None, None],
    );
    let mut picker = open_fixture(&mut client).unwrap();
    assert_eq!(picker.input(Input::Left).unwrap(), Outcome::Editing);
    assert_eq!(picker.rows()[0].role, Some("Implementer"));
    picker.input(Input::Right).unwrap();
    assert_eq!(picker.rows()[0].role, None);
    picker.input(Input::Right).unwrap();
    picker.input(Input::Down).unwrap();
    picker.input(Input::Right).unwrap();
    assert_eq!(picker.input(Input::Enter).unwrap(), Outcome::Conflict);
    picker.input(Input::Right).unwrap();
    let rows = picker.rows();
    assert_eq!(rows[0].role, Some("Lead"));
    assert_eq!(rows[1].role, Some("Implementer"));
    assert!(rows[1].focused);
    assert_eq!(picker.input(Input::Enter).unwrap(), Outcome::Applied);
    assert_eq!(picker.input(Input::Enter).unwrap(), Outcome::Applied);
    drop(picker);
    assert_eq!(client.submitted.len(), 1);
    assert_eq!(client.submitted[0].seats[0].role.as_deref(), Some("Lead"));
    assert_eq!(
        client.submitted[0].seats[1].role.as_deref(),
        Some("Implementer")
    );
}

#[test]
fn escape_discards_edits_even_if_enter_follows() {
    let mut client = fixture(
        Run::New {
            formation: "Release".into(),
        },
        [None, None],
    );
    let mut picker = open_fixture(&mut client).unwrap();
    picker.input(Input::Right).unwrap();
    assert_eq!(picker.input(Input::Esc).unwrap(), Outcome::Discarded);
    assert_eq!(picker.input(Input::Enter).unwrap(), Outcome::Discarded);
    drop(picker);
    assert!(client.submitted.is_empty());
}

#[test]
fn localizes_controls_and_displays_names_instead_of_ids() {
    let mut client = fixture(
        Run::Active {
            id: "internal-run".into(),
            formation: "Release".into(),
            started_at: "2026-12-08 12:00 UTC".into(),
        },
        [Some(0), None],
    );
    let mut picker = open_fixture(&mut client).unwrap();
    picker.input(Input::Right).unwrap();
    let english = PickerText::new(Language::English)
        .unwrap()
        .render(&picker)
        .unwrap();
    let japanese = PickerText::new(Language::Japanese)
        .unwrap()
        .render(&picker)
        .unwrap();
    for screen in [&english, &japanese] {
        assert!(screen.contains("Release"));
        assert!(screen.contains("2026-12-08 12:00 UTC"));
        assert!(screen.contains("> Editor"));
        assert!(screen.contains("Implementer"));
        assert!(!screen.contains("internal-"));
    }
    assert!(english.contains("Unassigned"));
    assert!(japanese.contains("未割り当て"));
}

#[test]
fn an_active_run_draft_can_move_a_role_between_panes() {
    let mut client = fixture(
        Run::Active {
            id: "internal-run".into(),
            formation: "Release".into(),
            started_at: "2026-12-08 12:00 UTC".into(),
        },
        [Some(0), None],
    );
    {
        let mut picker = open_fixture(&mut client).unwrap();
        picker.input(Input::Left).unwrap();
        picker.input(Input::Down).unwrap();
        picker.input(Input::Right).unwrap();
        assert_eq!(picker.input(Input::Enter).unwrap(), Outcome::Applied);
    }
    let [plan] = client.submitted.as_slice() else {
        panic!("expected one draft");
    };
    assert!(matches!(&plan.run, Run::Active { id, .. } if id == "internal-run"));
    assert_eq!(plan.seats[0].target.pane_id, "internal-pane-0");
    assert_eq!(plan.seats[0].role, None);
    assert_eq!(plan.seats[1].target.pane_id, "internal-pane-1");
    assert_eq!(plan.seats[1].role.as_deref(), Some("Lead"));
}

#[test]
fn a_failed_apply_does_not_resubmit_on_a_repeated_enter() {
    let mut client = fixture(
        Run::New {
            formation: "Release".into(),
        },
        [None, None],
    );
    client.fail_apply = true;
    {
        let mut picker = open_fixture(&mut client).unwrap();
        picker.input(Input::Right).unwrap();
        assert!(picker.input(Input::Enter).is_err());
        assert_eq!(
            picker.input(Input::Enter).unwrap(),
            Outcome::SubmissionFailed
        );
    }
    assert_eq!(client.submitted.len(), 1);
}

#[test]
fn explains_a_pending_session_in_both_languages() {
    let mut client = fixture(
        Run::New {
            formation: "Release".into(),
        },
        [None, None],
    );
    client.view.panes[0].seating_issue = Some(SeatingIssue {
        reason: SeatingIssueReason::IdentityPending.into(),
        recovery_action: SeatingRecoveryAction::InteractWithAgent.into(),
        ..Default::default()
    });
    let picker = open_fixture(&mut client).unwrap();
    for (language, guidance) in [
        (
            Language::English,
            [
                "Do not send input to this pane.",
                "Ask a human to complete the first turn",
                "then refresh seating.",
            ],
        ),
        (
            Language::Japanese,
            [
                "窓には入力を送らないでください。",
                "人にその窓で初回のやり取りをしてもらって",
                "配席を更新してください。",
            ],
        ),
    ] {
        let text = PickerText::new(language).unwrap().render(&picker).unwrap();
        for phrase in guidance {
            assert!(text.contains(phrase), "missing {phrase:?} in {text:?}");
        }
    }
}
