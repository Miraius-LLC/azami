//! A new agent in a Member's window takes the seat only with complete evidence.

use super::*;
use azami_application::{DeliveryCommand, DeliveryReceiptEvidence, RunCommand};
use azami_formation::{DeliveryId, Task, TaskId};
use azami_protocol::{
    WORKER_DIRECT_DELIVERY_CAPABILITY,
    azami::v1::{ContinuationBinding, ReplacedConversation},
};

const LEAD: &str = "lead";
const MEMBER: &str = "worker";

fn herdr(agent: &str, conversation: &str) -> String {
    serde_json::json!([format!("herdr:{agent}"), agent, conversation]).to_string()
}

fn native(pid: u32, conversation: &str) -> String {
    format!("claude:tty:{pid}:100:{conversation}")
}

fn pane(id: &str, window: &str, session: &str) -> ObservedPane {
    ObservedPane {
        pane_id: id.into(),
        window_id: Some(window.into()),
        session: ObservedSession {
            session_id: session.into(),
            window_rebind_verified: true,
            ..Default::default()
        }
        .into(),
        ..Default::default()
    }
}

/// Report that the pane's agent replaced an earlier conversation there.
fn replacing(mut pane: ObservedPane, old: (&str, &str)) -> ObservedPane {
    let window = pane.window_id.clone().unwrap();
    pane.session
        .as_option_mut()
        .unwrap()
        .replaced_conversations
        .push(ReplacedConversation {
            window: ContinuationBinding {
                pane_id: old.0.into(),
                session_id: old.1.into(),
                window_id: window,
                ..Default::default()
            }
            .into(),
            launch_ended: true,
            ..Default::default()
        });
    pane
}

/// Report that the pane's own conversation was in another window before.
fn moved(mut pane: ObservedPane, (id, window, session): (&str, &str, &str)) -> ObservedPane {
    pane.session.as_option_mut().unwrap().ended_predecessor = ContinuationBinding {
        pane_id: id.into(),
        session_id: session.into(),
        window_id: window.into(),
        ..Default::default()
    }
    .into();
    pane
}

struct Windows<'a>(&'a Fixture);

impl Windows<'_> {
    async fn connect(&self) {
        self.0.transport.connections.connect(
            "node",
            "generation",
            WorkerResources::default(),
            [
                WORKER_OBSERVATIONS_CAPABILITY,
                WORKER_DIRECT_DELIVERY_CAPABILITY,
            ]
            .map(str::to_owned)
            .into(),
        );
    }

    /// Seat one Member at a window, with its coordinator elsewhere.
    async fn seat(&self, team: &str, pane: &str, window: &str, session: &str) {
        let lead = format!("{team}-lead");
        self.seat_with(team, (pane, window, session), &lead).await;
    }

    async fn seat_with(
        &self,
        team: &str,
        (pane, window, session): (&str, &str, &str),
        lead_session: &str,
    ) {
        let seat = |member: &str, pane: &str, session: &str| SeatingChange::Add {
            role: RoleId(member.into()),
            member: MemberId(member.into()),
            binding: SeatBinding {
                node_id: "node".into(),
                pane_id: pane.into(),
                session_id: session.into(),
                window_id: None,
            },
        };
        let lead = format!("{team}-lead");
        self.0
            .transport
            .lifecycle
            .start_with_seating(
                &SeatingCommand {
                    run: &RunId(team.into()),
                    command_id: &format!("start-{team}"),
                    occurred_at: 1,
                    actor: &SeatingActor::Operator {
                        operator_id: "owner".into(),
                    },
                },
                InitialSeating {
                    start: RunStart {
                        definition: FormationDefinition::from_toml(
                            "version = 1\nid = 'team'\ncoordinator = 'lead'\n\
                             [[roles]]\nid = 'lead'\n[[roles]]\nid = 'worker'\n",
                        )
                        .unwrap(),
                        definition_digest: "fixture".into(),
                        azami_version: "test".into(),
                        policy_version: "1".into(),
                        enrolled_create: None,
                    },
                    operator_id: "owner".into(),
                    communication_tag: None,
                    source_run: None,
                    seats: vec![seat(LEAD, &lead, lead_session), seat(MEMBER, pane, session)],
                },
                |_| true,
            )
            .await
            .unwrap();
        self.remember(&lead, lead_session, &lead).await;
        self.remember(pane, session, window).await;
    }

    async fn remember(&self, pane: &str, session: &str, window: &str) {
        self.0
            .transport
            .storage
            .remember_direct_window("node", pane, session, window)
            .await
            .unwrap();
    }

    async fn view(&self, sequence: u64, panes: Vec<ObservedPane>) {
        self.0
            .rpc("WorkerService/ReportObservations", "directory-worker")
            .body(
                encode_proto(&ReportObservationsRequest {
                    connection_generation: "generation".into(),
                    sequence,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        ObservationSnapshot {
                            panes,
                            ..Default::default()
                        },
                    ))),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
    }

    /// Record one Task for the Member without delivering it.
    async fn issue(&self, team: &str, id: &str) -> TaskId {
        let run = RunId(team.into());
        let task = TaskId(format!("task:{id}"));
        let lead = format!("{team}-lead");
        self.0
            .transport
            .lifecycle
            .create_task_with_fenced_delivery_ordered(
                &RunCommand {
                    run: &run,
                    command_id: &format!("issue-{id}"),
                    occurred_at: now_ms().unwrap(),
                },
                &RunPrincipal {
                    placement_event: None,
                    run: run.clone(),
                    role: RoleId(LEAD.into()),
                    member: MemberId(LEAD.into()),
                    binding: SeatBinding {
                        node_id: "node".into(),
                        pane_id: lead.clone(),
                        session_id: lead,
                        window_id: None,
                    },
                },
                Task {
                    id: task.clone(),
                    member: MemberId(MEMBER.into()),
                    summary: "Continue in the same window".into(),
                    touching: vec![],
                    acceptance: vec!["Report the result".into()],
                },
                azami_storage::TaskOfferChecks::default(),
                |_, _| Ok(("generation".into(), true)),
            )
            .await
            .unwrap();
        task
    }

    /// Record that the earlier agent received the Task.
    async fn receive(&self, team: &str, task: &TaskId) {
        let run = self
            .0
            .transport
            .lifecycle
            .load_run(&RunId(team.into()))
            .await
            .unwrap()
            .unwrap();
        let delivery = run
            .delivery_recovery_summaries()
            .into_iter()
            .find(|summary| summary.task_id == task.0)
            .unwrap()
            .current_delivery_id;
        self.0
            .transport
            .lifecycle
            .record_delivery_receipt_with_credential(
                ("node", None),
                &DeliveryCommand {
                    delivery: &DeliveryId(delivery),
                    command_id: &format!("receipt-{}", task.0),
                    occurred_at: now_ms().unwrap(),
                },
                None,
                DeliveryReceiptEvidence::PaneHandoff,
                None,
                || Ok(()),
            )
            .await
            .unwrap();
    }

    /// Count the coordinator's waiting notices about one Task.
    async fn notices(&self, team: &str, task: &TaskId) -> usize {
        let lead = format!("{team}-lead");
        self.0
            .transport
            .storage
            .waiting_direct_messages_for_window("node", Some(&lead), Some(&lead))
            .await
            .unwrap()
            .ready
            .iter()
            .filter(|notice| notice.delivery_id == format!("non-delivery:task-notice:{}", task.0))
            .count()
    }

    async fn place(&self, team: &str, member: &str) -> (String, String) {
        let binding = self
            .0
            .transport
            .lifecycle
            .load_run(&RunId(team.into()))
            .await
            .unwrap()
            .unwrap()
            .seat_binding(&MemberId(member.into()))
            .unwrap()
            .clone();
        (binding.pane_id, binding.session_id)
    }
}

async fn windows(case: impl AsyncFn(Windows<'_>)) {
    Fixture::sqlite(async |fixture| {
        let windows = Windows(fixture);
        windows.connect().await;
        case(windows).await;
    })
    .await;
}

#[tokio::test]
async fn sqlite_new_agent_takes_the_ended_agents_member_seat() {
    windows(async |windows| {
        let cases = [
            // An adapter can keep one pane address for every agent.
            (
                "adapter",
                "p1",
                herdr("claude", "a"),
                "p1",
                herdr("claude", "b"),
            ),
            (
                "kinds",
                "p2",
                herdr("codex", "c"),
                "p2",
                herdr("claude", "d"),
            ),
            // An ordinary terminal can address two kinds of agent differently.
            ("plain", "p3", native(41, "e"), "p3", native(42, "f")),
            ("address", "shared-4", "agy:g".into(), "p4", native(43, "h")),
        ];
        let window = |team: &str| format!("window-{team}");
        for (team, old_pane, old, ..) in &cases {
            windows.seat(team, old_pane, &window(team), old).await;
        }
        let next = |sequence| {
            windows.view(
                sequence,
                cases
                    .iter()
                    .map(|(team, old_pane, old, new_pane, new)| {
                        replacing(pane(new_pane, &window(team), new), (old_pane, old))
                    })
                    .collect(),
            )
        };
        next(1).await;
        for (team, _, _, new_pane, new) in &cases {
            assert_eq!(
                windows.place(team, MEMBER).await,
                ((*new_pane).to_owned(), new.clone()),
                "{team}"
            );
        }

        // The earlier conversations return elsewhere and recover nothing, even
        // when the Worker names the window where each of them ended.
        let returned =
            |(team, old_pane, old, new_pane, new): &(&str, &str, String, &str, String)| {
                let address = format!("returned-{team}");
                let elsewhere = moved(
                    pane(&address, &address, old),
                    (old_pane, &window(team), old),
                );
                [pane(new_pane, &window(team), new), elsewhere]
            };
        windows
            .view(2, cases.iter().flat_map(returned).collect())
            .await;
        next(3).await;
        for (team, _, _, new_pane, new) in &cases {
            assert_eq!(
                windows.place(team, MEMBER).await,
                ((*new_pane).to_owned(), new.clone()),
                "{team} after its earlier conversation returned"
            );
        }
    })
    .await;
}

#[tokio::test]
async fn sqlite_ended_agents_own_row_does_not_keep_its_seat() {
    windows(async |windows| {
        // A terminal host can list an agent for a while after it ended, and a new
        // agent can first be seen through the terminal itself.
        for (sequence, (team, listed, new_window, follows)) in (1..).zip([
            ("listed", "listed", "tty-listed", true),
            ("same-window", "same-window", "same-window", false),
            ("other-row", "other-row-copy", "tty-other-row", false),
            ("running", "running", "tty-running", false),
        ]) {
            let old = herdr("codex", team);
            let new = native(51, team);
            windows.seat(team, team, team, &old).await;
            let mut row = pane(listed, listed, &old);
            row.session.as_option_mut().unwrap().window_rebind_verified = team == "running";
            let mut next = replacing(pane(new_window, new_window, &new), (team, &old));
            if next.pane_id == row.pane_id {
                next.pane_id = format!("tty-{team}");
            }
            next.session.as_option_mut().unwrap().replaced_conversations[0]
                .window
                .as_option_mut()
                .unwrap()
                .window_id = team.into();
            windows.view(sequence, vec![row, next]).await;
            let place = windows.place(team, MEMBER).await;
            assert_eq!(place.1, if follows { new } else { old }, "{team}");
        }
    })
    .await;
}

#[tokio::test]
async fn sqlite_member_seat_waits_when_any_takeover_evidence_is_missing() {
    windows(async |windows| {
        let old = |team: &str| herdr("claude", &format!("old-{team}"));
        let new = |team: &str| herdr("claude", &format!("new-{team}"));
        let teams = [
            "no-proof",
            "unverified",
            "two-agents",
            "seen-elsewhere",
            "old-alive",
            "shared-window",
            "shared-alias",
            "seated-elsewhere",
            "other-window",
        ];
        for team in teams {
            windows.seat(team, team, team, &old(team)).await;
        }
        // A second Team holds the same window for another conversation.
        windows
            .seat(
                "neighbor",
                "shared-window",
                "shared-window",
                &new("neighbor"),
            )
            .await;
        // The same window can have a second address.
        windows
            .seat("alias", "tty-alias", "shared-alias", &new("alias"))
            .await;
        // The new conversation already works for another Team.
        windows
            .seat("employer", "employer", "employer", &new("seated-elsewhere"))
            .await;

        let took = |team: &str| replacing(pane(team, team, &new(team)), (team, &old(team)));
        let mut unverified = took("unverified");
        unverified
            .session
            .as_option_mut()
            .unwrap()
            .window_rebind_verified = false;
        let mut other_window = took("other-window");
        other_window
            .session
            .as_option_mut()
            .unwrap()
            .replaced_conversations[0]
            .window
            .as_option_mut()
            .unwrap()
            .window_id = "reused".into();
        windows
            .view(
                1,
                vec![
                    pane("no-proof", "no-proof", &new("no-proof")),
                    unverified,
                    took("two-agents"),
                    pane("beside", "two-agents", &new("beside")),
                    took("seen-elsewhere"),
                    pane("copy", "copy", &new("seen-elsewhere")),
                    took("old-alive"),
                    pane("old-copy", "old-copy", &old("old-alive")),
                    took("shared-window"),
                    took("shared-alias"),
                    took("seated-elsewhere"),
                    other_window,
                ],
            )
            .await;
        for team in teams {
            assert_eq!(
                windows.place(team, MEMBER).await,
                (team.to_owned(), old(team)),
                "{team}"
            );
        }
        assert_eq!(windows.place("neighbor", MEMBER).await.1, new("neighbor"));
        assert_eq!(
            windows.place("employer", MEMBER).await.1,
            new("seated-elsewhere")
        );
    })
    .await;
}

#[tokio::test]
async fn sqlite_coordinator_seat_keeps_its_own_continuation_rule() {
    windows(async |windows| {
        // An ordinary terminal never moved a coordinator to another launch.
        let run = RunId("owned".into());
        windows
            .0
            .seed_at_session(&run.0, "owner", &native(51, "old"))
            .await;
        windows.remember(&run.0, &native(51, "old"), &run.0).await;
        windows
            .view(
                1,
                vec![replacing(
                    pane(&run.0, &run.0, &native(52, "new")),
                    (&run.0, &native(51, "old")),
                )],
            )
            .await;
        assert_eq!(windows.place(&run.0, "leader").await.1, native(51, "old"));
    })
    .await;
}

#[tokio::test]
async fn sqlite_waiting_member_seat_tells_its_coordinator_about_open_tasks() {
    windows(async |windows| {
        let old = herdr("claude", "old");
        windows.seat("unread", "unread", "unread", &old).await;
        let received = herdr("claude", "received");
        windows
            .seat("received", "received", "received", &received)
            .await;
        let unread = windows.issue("unread", "unread").await;
        let started = windows.issue("received", "started").await;
        windows.receive("received", &started).await;
        // The Worker that saw the earlier agents end is gone.
        windows
            .view(
                1,
                ["unread-lead", "received-lead"]
                    .map(|lead| pane(lead, lead, lead))
                    .into_iter()
                    .chain(
                        ["unread", "received"]
                            .map(|team| pane(team, team, &herdr("claude", &format!("new-{team}")))),
                    )
                    .collect(),
            )
            .await;
        assert_eq!(windows.place("unread", MEMBER).await.1, old);
        assert_eq!(windows.place("received", MEMBER).await.1, received);
        // Neither Member looks idle or busy through the other conversation.
        for (team, session) in [("unread", &old), ("received", &received)] {
            let shown = windows.0.transport.connections.member_observation(
                Some(&SeatBinding {
                    node_id: "node".into(),
                    pane_id: team.into(),
                    session_id: session.clone(),
                    window_id: None,
                }),
                false,
            );
            assert!(!shown.available && shown.activity.is_none(), "{team}");
            assert_eq!(shown.reason.as_deref(), Some("session_mismatch"), "{team}");
        }
        assert_eq!(windows.notices("unread", &unread).await, 1);
        // A Task that the earlier agent received needs no delivery notice.
        assert_eq!(windows.notices("received", &started).await, 0);
    })
    .await;
}

#[tokio::test]
async fn sqlite_new_agent_receives_no_input_that_the_earlier_agent_may_have() {
    for (earlier, launch_ended) in [("codex", true), ("claude", true), ("claude", false)] {
        uncertain_input_after_a_takeover(earlier, launch_ended).await;
    }
}

async fn uncertain_input_after_a_takeover(earlier: &str, launch_ended: bool) {
    windows(async |windows| {
        let (old, new) = (herdr(earlier, "old"), herdr("claude", "new"));
        windows.seat("team", "pane", "window", &old).await;
        windows
            .view(
                1,
                vec![
                    pane("team-lead", "team-lead", "team-lead"),
                    pane("pane", "window", &old),
                ],
            )
            .await;
        let task = windows.issue("team", "started").await;
        windows.receive("team", &task).await;
        let run = RunId("team".into());
        let member = MemberId(MEMBER.into());
        let mut deliveries = Vec::new();
        for body in ["offered", "waiting"] {
            let message = super::window_seating::write_window_message(
                windows.0,
                &run,
                &member,
                ("team-lead", "team-lead"),
                body,
            )
            .await;
            deliveries.push(format!("delivery:{}", message.message_id));
        }
        let store = &windows.0.transport.storage;
        let claim = async |delivery: &str, session: &str, reference: &str| {
            store
                .claim_direct_offer(delivery, "node", "window", session, &member, reference)
                .await
                .unwrap()
        };
        assert!(claim(&deliveries[0], &old, "10000001").await.is_some());

        let mut next = replacing(pane("pane", "window", &new), ("pane", &old));
        next.session.as_option_mut().unwrap().replaced_conversations[0].launch_ended = launch_ended;
        windows
            .view(2, vec![pane("team-lead", "team-lead", "team-lead"), next])
            .await;
        assert_eq!(windows.place("team", MEMBER).await.1, new);
        assert_eq!(claim(&deliveries[0], &new, "10000002").await, None);
        // Its sender learns at once that an agent which is gone may have had it.
        let notices = store
            .waiting_direct_messages_for_window("node", Some("team-lead"), Some("team-lead"))
            .await
            .unwrap()
            .ready;
        let told = notices
            .iter()
            .any(|notice| notice.delivery_id == format!("non-delivery:{}", deliveries[0]));
        assert_eq!(told, launch_ended, "{earlier}");
        assert!(claim(&deliveries[1], &new, "10000003").await.is_some());
        let run = windows
            .0
            .transport
            .lifecycle
            .load_run(&run)
            .await
            .unwrap()
            .unwrap();
        // The started Task stays open without a second delivery.
        assert!(run.task(&task).is_some_and(|state| !state.is_closed()));
        assert!(run.delivery_recovery_summaries().is_empty());
    })
    .await;
}

#[tokio::test]
async fn sqlite_reserved_restart_seats_its_own_new_agent() {
    use azami_storage::managed_restart::{ExitedLaunch, RestartIntent};
    windows(async |windows| {
        let (team, old, new) = ("restart", native(61, "before"), native(62, "after"));
        windows.seat(team, "p", "p", &old).await;
        let _reader = windows
            .0
            .transport
            .storage
            .register_ledger_reader()
            .await
            .unwrap();
        let secret = digest("directory-worker");
        let worker = (windows.0.origin.as_str(), &secret);
        let run = RunId(team.into());
        let lead = format!("{team}-lead");
        let coordinator = SeatBinding {
            node_id: "node".into(),
            pane_id: lead.clone(),
            session_id: lead,
            window_id: None,
        };
        let replacement = SeatBinding {
            node_id: "node".into(),
            pane_id: "p".into(),
            session_id: new.clone(),
            window_id: None,
        };
        let launch = ExitedLaunch {
            parent: "10000000-0000-4000-8000-000000000001".into(),
            session: old.clone(),
        };
        let storage = &windows.0.transport.storage;
        storage
            .managed_restart_request(
                ("restart", &MemberId(MEMBER.into())),
                (&run, &MemberId(LEAD.into()), &coordinator, worker),
                Some(RestartIntent {
                    origin: &windows.0.origin,
                    successor_session: "after",
                    successor_member: "successor",
                }),
                None,
                |_| Ok(launch.clone()),
                |_| Ok(()),
            )
            .await
            .unwrap()
            .unwrap();
        let claimed = storage
            .claim_managed_restart(("node", "p"), worker, &launch, |_, _| async { Some(()) })
            .await
            .unwrap()
            .unwrap();
        assert_eq!(claimed.phase, "claimed");

        // The Worker can report the new agent before the launcher settles its claim.
        windows
            .view(1, vec![replacing(pane("p", "p", &new), ("p", &old))])
            .await;
        assert_eq!(windows.place(team, MEMBER).await, ("p".into(), old));
        let settled = storage
            .complete_managed_restart(
                "node",
                worker,
                ("restart", &launch),
                (&replacement, "after"),
                |_| async { Ok(()) },
            )
            .await
            .unwrap();
        assert_eq!(settled.phase, "seated");
        assert_eq!(windows.place(team, "successor").await, ("p".into(), new));
    })
    .await;
}

#[tokio::test]
async fn sqlite_resumed_conversation_takes_the_seat_waiting_in_its_window() {
    windows(async |windows| {
        // Each conversation returns where another agent had taken over its seat.
        // The Worker also names where the conversation itself was before.
        for (sequence, (team, before)) in (1..).zip([("back", "back"), ("visitor", "away")]) {
            let (first, back) = (native(71, team), native(73, team));
            let other = herdr("codex", team);
            windows.seat(team, team, team, &other).await;
            let pane = replacing(pane(team, team, &back), (team, &other));
            windows
                .view(sequence, vec![moved(pane, (before, before, &first))])
                .await;
            assert_eq!(windows.place(team, MEMBER).await, (team.into(), back));
        }
    })
    .await;
}

#[tokio::test]
async fn sqlite_conversation_keeps_its_own_seat_over_one_waiting_in_its_new_window() {
    windows(async |windows| {
        let (old, new) = (native(81, "own"), native(82, "own"));
        let waiting = herdr("codex", "waiting");
        windows.seat("own", "before", "before", &old).await;
        windows.seat("waiting", "after", "after", &waiting).await;
        let pane = replacing(pane("after", "after", &new), ("after", &waiting));
        windows
            .view(1, vec![moved(pane, ("before", "before", &old))])
            .await;
        assert_eq!(windows.place("own", MEMBER).await, ("after".into(), new));
        assert_eq!(windows.place("waiting", MEMBER).await.1, waiting);
    })
    .await;
}

#[tokio::test]
async fn sqlite_new_agent_finds_the_one_seat_among_ended_conversations() {
    windows(async |windows| {
        let session = |team: &str, name: &str| herdr("claude", &format!("{team}-{name}"));
        for (sequence, team) in (1..).zip(["one", "several", "split"]) {
            let (seated, passing) = (session(team, "seated"), session(team, "passing"));
            windows.seat(team, team, team, &seated).await;
            let task = windows.issue(team, team).await;
            let second = format!("second-{team}");
            // One window can keep two addresses for the agents it has shown.
            let address = if team == "split" { "tty-split" } else { team };
            if team != "one" {
                windows.seat(&second, address, address, &passing).await;
            }
            let new = session(team, "new");
            let mut panes = vec![];
            for team in [team, &second] {
                let lead = format!("{team}-lead");
                panes.push(pane(&lead, &lead, &lead));
            }
            let mut taken = replacing(pane(team, team, &new), (address, &passing));
            let ended = &mut taken
                .session
                .as_option_mut()
                .unwrap()
                .replaced_conversations;
            ended[0].window.as_option_mut().unwrap().window_id = address.into();
            panes.push(replacing(taken, (team, &seated)));
            let other = if team == "one" {
                None
            } else {
                Some(windows.issue(&second, &second).await)
            };
            windows.view(sequence, panes).await;
            let place = windows.place(team, MEMBER).await.1;
            if team == "one" {
                assert_eq!(place, new);
            } else {
                // Two seats wait here, so each coordinator decides.
                assert_eq!(place, seated);
                assert_eq!(windows.place(&second, MEMBER).await.1, passing);
                assert_eq!(windows.notices(team, &task).await, 1, "{team}");
                assert_eq!(
                    windows.notices(&second, &other.unwrap()).await,
                    1,
                    "{second}"
                );
            }
        }
    })
    .await;
}

#[tokio::test]
async fn sqlite_sender_learns_that_a_coordinators_ended_agent_may_have_had_a_message() {
    windows(async |windows| {
        let (old, new) = (herdr("claude", "old"), herdr("claude", "new"));
        windows
            .seat_with("team", ("sender", "sender", "sender"), &old)
            .await;
        let sender = || pane("sender", "sender", "sender");
        windows
            .view(1, vec![sender(), pane("team-lead", "team-lead", &old)])
            .await;
        let message = super::window_seating::write_window_message(
            windows.0,
            &RunId("team".into()),
            &MemberId(LEAD.into()),
            ("sender", "sender"),
            "offered",
        )
        .await;
        let delivery = format!("delivery:{}", message.message_id);
        let store = &windows.0.transport.storage;
        let lead = MemberId(LEAD.into());
        assert!(
            store
                .claim_direct_offer(&delivery, "node", "team-lead", &old, &lead, "20000001")
                .await
                .unwrap()
                .is_some()
        );
        let next = replacing(pane("team-lead", "team-lead", &new), ("team-lead", &old));
        windows.view(2, vec![sender(), next]).await;
        assert_eq!(windows.place("team", LEAD).await.1, new);
        let notices = store
            .waiting_direct_messages_for_window("node", Some("sender"), Some("sender"))
            .await
            .unwrap()
            .ready;
        assert!(
            notices
                .iter()
                .any(|notice| notice.delivery_id == format!("non-delivery:{delivery}"))
        );
    })
    .await;
}
