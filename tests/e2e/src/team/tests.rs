use std::{cell::RefCell, rc::Rc};

use serde_json::json;

use super::*;

const TEAM: &str = "run:probe";
const IDS: [&str; 4] = ["lead", "one", "two", "outside"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fault {
    None,
    Membership,
    Messages,
    DuplicateMessage,
    Tasks,
    MissingResult,
    Outcome,
    Separation,
    PreviousTeam,
    WrongRoles,
    OpenInHistory,
    WrongSentMessage,
    DoubleBody,
    UnauthorizedRead,
    WrongAssignment,
}

const PREVIOUS_BODY: &str = "Message from the earlier Team.";
#[derive(Default)]
struct Replay {
    input: [Vec<String>; 4],
    messages: Vec<Value>,
    task: Value,
    closed: bool,
    reports: Vec<Value>,
}

struct Window {
    index: usize,
    fault: Fault,
    replay: Rc<RefCell<Replay>>,
}

impl Conversation for Window {
    async fn invoke(&mut self, args: &[&str], stdin: Option<&str>) -> Result<Value> {
        let mut replay = self.replay.borrow_mut();
        let member = IDS[self.index];
        let members: Vec<_> = IDS[..3]
            .iter()
            .enumerate()
            .map(|(index, id)| {
                json!({
                    "member_id": id,
                    "role_id": if self.fault == Fault::WrongRoles { "reviewer" } else { *id },
                    "is_coordinator": index == 0 && self.fault != Fault::WrongRoles,
                    "seat": {"node_id": "node", "pane_id": format!("pane-{index}")},
                })
            })
            .collect();
        let context = |team, result| {
            json!({
                "result": {"contexts": [{"actor": {"team_id": team, "member_id": member}, "result": result}]}
            })
        };
        Ok(match args {
            ["team", "list"] if self.fault == Fault::Membership => {
                json!({"result": {"teams": [{"team_id": TEAM}, {"team_id": "run:partial"}]}})
            }
            ["team", "list"] => json!({"result": {"teams": [{"team_id": TEAM}]}}),
            ["team", "show", "run:old"] => {
                context("run:old", json!({"team_id": "run:old", "ended": true}))
            }
            ["team", "show", TEAM] | ["member", "show", "--team", TEAM] => context(
                TEAM,
                json!({"team_id": TEAM, "ended": false, "seated_roles": 3,
                    "member_overview": {"members": members}}),
            ),
            ["member", "show", "coordinator", "--team", TEAM] => {
                let coordinators: Vec<_> = members
                    .into_iter()
                    .filter(|row| row["is_coordinator"] == true)
                    .collect();
                context(TEAM, json!({"member_overview": {"members": coordinators}}))
            }
            ["message", "write", "member", recipient, "--team", TEAM] => {
                let recipient = recipient.strip_prefix("id=").unwrap();
                let to = IDS.iter().position(|id| *id == recipient).unwrap();
                let body = stdin.unwrap();
                let id = format!("message:{}", replay.messages.len());
                if self.fault != Fault::Messages {
                    replay.input[to].push(if self.fault == Fault::DoubleBody {
                        format!("{body}\n{body}")
                    } else {
                        body.into()
                    });
                }
                if self.fault == Fault::DuplicateMessage {
                    replay.input[to].push(body.into());
                }
                if self.fault == Fault::Separation {
                    replay.input[3].push(body.into());
                }
                replay.messages.push(json!({
                    "message_id": id, "body": body, "preview": body, "recipient_member_id": recipient,
                    "source_member_id": member, "recipient_team_id": TEAM, "source_team_id": TEAM,
                    "delivery_stage": if self.fault == Fault::Outcome { "unknown" } else { "started" }
                }));
                json!({"result": {"message_id": id}})
            }
            ["message", "read", id, "--team", TEAM] => {
                let row = one(&replay.messages, "message_id", id)?;
                check(
                    row["recipient_member_id"] == member || self.fault == Fault::UnauthorizedRead,
                    "wrong reader",
                )?;
                json!({"result": {"messages": [row]}})
            }
            ["message", "list", "--team", TEAM] => {
                let mut rows = replay.messages.clone();
                if self.fault == Fault::WrongSentMessage {
                    for row in &mut rows {
                        row["recipient_team_id"] = json!("run:other");
                        row["recipient_member_id"] = json!("outside");
                        row["preview"] = json!("An unrelated body.");
                    }
                }
                json!({"messages": rows})
            }
            [
                "task",
                "create",
                "id=one",
                "--team",
                TEAM,
                "--summary",
                summary,
                "--command-id",
                command,
            ] => {
                let id = format!("task:{command}");
                replay.input[1].push(format!("Task {id}\n{summary}"));
                replay.task = json!({"task_id": id, "command_id": command,
                    "summary": if self.fault == Fault::WrongAssignment { "Wrong Task" } else { *summary },
                    "assignee_member_id": "one", "status": "open",
                    "delivery_receipts": [{"stage_code": "turn_started"}]});
                replay.reports.clear();
                replay.closed = false;
                json!({"result": {"task_id": id}})
            }
            ["task", "write", id, "--kind", kind, "--team", TEAM] => {
                let body = stdin.unwrap();
                let report = format!("report:{kind}");
                // The legitimate Report header repeats the Task ID.
                if self.fault != Fault::MissingResult || *kind != "result" {
                    replay.input[0].push(format!("Task {id} | {kind}\n{body}"));
                }
                // An outcome notice can quote the body to its sender.
                replay.input[1].push(format!("Unconfirmed · {body}"));
                replay
                    .reports
                    .push(json!({"report_id": report, "task_id": id,
                    "kind": kind, "body": body, "member_id": member}));
                json!({"result": {"report_id": report}})
            }
            ["task", "read", _, "--team", TEAM]
            | ["task", "read", _, "--history", "--team", TEAM] => {
                json!({"result": {"reports": replay.reports}})
            }
            ["task", "close", _, "--team", TEAM] => {
                replay.closed = self.fault != Fault::Tasks;
                if self.fault != Fault::OpenInHistory {
                    replay.task["status"] = json!("closed");
                }
                json!({"result": {}})
            }
            ["task", "list", "--team", TEAM] if replay.closed => {
                context(TEAM, json!({"entries": []}))
            }
            ["task", "list", "--team", TEAM] | ["task", "list", "--all", "--team", TEAM] => {
                context(TEAM, json!({"entries": [replay.task]}))
            }
            _ => {
                return Err(io::Error::other(format!("unexpected CLI invocation {args:?}")).into());
            }
        })
    }

    async fn invoke_failure(&mut self, args: &[&str]) -> Result<Value> {
        if self.fault == Fault::UnauthorizedRead {
            let _ = self.invoke(args, None).await?;
            return Ok(json!({}));
        }
        match args {
            ["message", "read", id, "--team", TEAM] => {
                let replay = self.replay.borrow();
                let row = one(&replay.messages, "message_id", id)?;
                check(
                    row["recipient_member_id"] != IDS[self.index],
                    "reader owns Message",
                )?;
                Ok(json!({"code": "message_not_found"}))
            }
            _ => Err(io::Error::other("unexpected refusal probe").into()),
        }
    }

    async fn shows_once(&self, marker: &str) -> Result<()> {
        check(
            self.matches(|input| usize::from(input.contains(marker)))?,
            "input did not reach the conversation",
        )
    }

    fn has_input_line(&self, body: &str) -> Result<bool> {
        self.matches(|input| input.lines().filter(|line| *line == body).count())
    }
}

impl Window {
    fn matches(&self, matches: impl Fn(&str) -> usize) -> Result<bool> {
        let replay = self.replay.borrow();
        let count = replay.input[self.index]
            .iter()
            .map(|input| matches(input))
            .sum();
        one_input(count)
    }
}

#[tokio::test]
#[ignore = "Run the shared E2E assertion checks explicitly"]
async fn diagnoses_each_broken_property() {
    let mut missed = Vec::new();
    for (fault, stage, label) in [
        (Fault::None, "", "None"),
        (Fault::Membership, "membership", "Membership"),
        (Fault::Messages, "messages", "Messages"),
        (Fault::DuplicateMessage, "messages", "DuplicateMessage"),
        (Fault::Tasks, "tasks", "Tasks"),
        (Fault::MissingResult, "tasks", "MissingResult"),
        (Fault::Outcome, "clear outcome", "Outcome"),
        (Fault::Separation, "separation", "Separation"),
        (Fault::PreviousTeam, "separation", "PreviousTeam"),
        (
            Fault::WrongRoles,
            "membership",
            "wrong Roles and no coordinator",
        ),
        (
            Fault::OpenInHistory,
            "clear outcome",
            "Task open in history",
        ),
        (
            Fault::WrongSentMessage,
            "clear outcome",
            "wrong sender view",
        ),
        (Fault::DoubleBody, "separation", "two bodies in one input"),
        (
            Fault::UnauthorizedRead,
            "separation",
            "unrelated Member read",
        ),
        (
            Fault::WrongAssignment,
            "tasks",
            "wrong assignment for the assignee",
        ),
    ] {
        let replay = Rc::new(RefCell::new(Replay::default()));
        if fault == Fault::PreviousTeam {
            replay.borrow_mut().input[0].push(PREVIOUS_BODY.into());
        }
        let [mut a, mut b, mut c, outside] = [0, 1, 2, 3].map(|index| Window {
            index,
            fault,
            replay: replay.clone(),
        });
        let observers = [&outside];
        let config = || TeamCheck {
            check_private_read: true,
            other_windows: &observers,
            previous_teams: &["run:old"],
            foreign_inputs: &[PREVIOUS_BODY],
            ..TeamCheck::new(TEAM)
        };
        let result = assert_team_alive(
            config(),
            [
                Seat::new(IDS[0], "lead", &mut a),
                Seat::new(IDS[1], "one", &mut b),
                Seat::new(IDS[2], "two", &mut c),
            ],
        )
        .await;
        if fault == Fault::None {
            result.unwrap();
            // No state or probe text from the first pass can satisfy the second.
            assert_team_alive(
                config(),
                [
                    Seat::new(IDS[0], "lead", &mut a),
                    Seat::new(IDS[1], "one", &mut b),
                    Seat::new(IDS[2], "two", &mut c),
                ],
            )
            .await
            .unwrap();
            assert_eq!(replay.borrow().messages.len(), 8);
        } else {
            let Err(error) = result else {
                println!("MISSED {label}: Ok(())");
                missed.push(label);
                continue;
            };
            let error = error.to_string();
            assert!(
                error.starts_with(&format!("Team liveness / {stage}:")),
                "{error}"
            );
            println!("DETECTED {label}: {error}");
        }
    }
    assert!(missed.is_empty(), "missed {missed:?}");
}
