use crate::{Member, Result, World, providers::Provider};

use super::{create, list, seat, string};

pub(in crate::scenarios) async fn report(
    reviewer: &mut Member,
    task: &str,
    kind: &str,
    body: &str,
) -> Result<String> {
    let written = reviewer
        .invoke(&["task", "write", task, "-k", kind], Some(body))
        .await?;
    Ok(string(&written["result"]["report_id"])?.to_owned())
}

pub async fn run(
    world: &World,
    provider: &Provider,
    lead: &mut Member,
    reviewer: &mut Member,
) -> Result<()> {
    let mut team = seat(world, provider, lead, reviewer).await?;
    let summary = "Task write request marker";
    let task = create::issue(lead, &team.recipient(), summary).await?;
    crate::team::await_task_delivery(lead, reviewer, &team.id, &task, summary).await?;

    let progress = "Task write progress marker";
    let args = [
        "task",
        "write",
        &task,
        "-k",
        "progress",
        "-c",
        "task-write-case",
    ];
    let written = reviewer.invoke(&args, Some(progress)).await?;
    let report_id = string(&written["result"]["report_id"])?;
    lead.await_input_line(progress).await?;
    let replayed = reviewer.invoke(&args, Some(progress)).await?;

    let result = "Task write result marker";
    report(reviewer, &task, "result", result).await?;
    team.check(lead, reviewer).await?;
    assert_eq!(replayed["result"]["report_id"], report_id, "{replayed}");
    lead.await_input_line(result).await?;
    for body in [progress, result] {
        assert!(lead.has_input_line(body)?, "missing Report input: {body}");
        assert!(
            !reviewer.has_matching_input(|input| {
                input.starts_with("Azami · Report · ") && input.contains(body)
            })?,
            "sender received an unconfirmed notice for Report: {body}"
        );
    }
    let listed = list::get(lead, false).await?;
    assert_eq!(list::entry(&listed, &task)?["status"], "result_submitted");
    Ok(())
}

pub async fn while_coordinator_closed(
    world: &World,
    coordinator: &Provider,
    recipient: &Provider,
    worker_log: &std::path::Path,
) -> Result<()> {
    use crate::world::departure::{ready_target, wait_for_departure};
    use std::io;

    const SUMMARY: &str = "Task for the closed coordinator";
    const BODY: &str = "Result recorded while the coordinator terminal was closed.";
    let retain = std::env::var_os("AZAMI_E2E_RETAIN_TERMINAL").is_some();
    if std::env::var_os("AZAMI_E2E_REOPEN_MEMBER").is_some() {
        return reopen_member(world, coordinator, recipient, retain).await;
    }
    let real = crate::world::AgentMode::selected()? == crate::world::AgentMode::Real;
    let terminal = if real {
        Some(world.retained_terminal("coordinator").await?)
    } else {
        None
    };
    let mut lead = if let Some(terminal) = &terminal {
        coordinator
            .start_on(world, "closed-coordinator", terminal.duplicate()?)
            .await?
    } else {
        coordinator.start(world, "closed-coordinator").await?
    };
    let mut reviewer = recipient.start(world, "reviewer").await?;
    let old_target = ready_target(world, &mut lead).await?;
    let mut team = seat(world, recipient, &mut lead, &mut reviewer).await?;
    let task = create::issue(&mut lead, &team.recipient(), SUMMARY).await?;
    crate::team::await_task_delivery(&mut lead, &reviewer, &team.id, &task, SUMMARY).await?;
    let session = if real {
        lead.control_session_id()?.to_string()
    } else {
        lead.session_id()
            .ok_or_else(|| io::Error::other("no coordinator conversation"))?
            .to_owned()
    };
    let prior_tty = terminal
        .as_ref()
        .map(|terminal| terminal.tty())
        .transpose()?;
    let retained_terminal = if let Some(terminal) = terminal {
        terminal.request_agent_exit()?;
        lead.await_terminal_exit().await?;
        if retain {
            Some(terminal)
        } else {
            terminal.close_retained().await?;
            None
        }
    } else {
        drop(lead.end_agent().await?);
        None
    };
    wait_for_departure(&mut reviewer, world.deadline.at(), &old_target).await?;
    println!("COORDINATOR CLOSED {old_target} {session} {prior_tty:?}");
    let report_id = report(&mut reviewer, &task, "result", BODY).await?;
    println!("RESULT RECORDED WHILE CLOSED {report_id}");
    let outcome = async {
        let mut lead = coordinator
            .resume(
                world,
                if real {
                    "closed-coordinator"
                } else {
                    "resumed-coordinator"
                },
                retained_terminal,
                &session,
            )
            .await?;
        let received = lead.await_input_line(BODY).await;
        println!("RESULT ARRIVED BEFORE CLI {}", received.is_ok());
        let listed = list::get(&mut lead, true)
            .await
            .and_then(|list| Ok(list::entry(&list, &task)?["status"].clone()));
        println!("COORDINATOR TASK LIST {listed:?}");
        let read = lead
            .invoke(
                &["task", "read", &task, "--history", "--team", &team.id],
                None,
            )
            .await;
        let exact = read
            .as_ref()
            .is_ok_and(|read| has_result(read, &report_id, &task, BODY));
        println!("COORDINATOR TASK READ {exact}");
        if let Err(error) = read {
            println!("COORDINATOR TASK READ ERROR {error}");
        }

        let resumed = if real {
            lead.control_session_id().map(|id| id.to_string())
        } else {
            lead.session_id()
                .map(str::to_owned)
                .ok_or_else(|| io::Error::other("no resumed conversation").into())
        };
        println!("COORDINATOR RESUMED {resumed:?}");
        let new_target = if real {
            reopened_target(&mut lead, &old_target, retain).await
        } else {
            let target = ready_target(world, &mut lead).await?;
            assert_ne!(target, old_target);
            target
        };
        println!("REOPEN target={new_target} retained={retain} prior_tty={prior_tty:?}");
        if !exact {
            let recovery = lead
                .invoke(&["member", "move", "lead", "--team", &team.id], None)
                .await;
            println!("RECOVERY member move lead --team {}: {recovery:?}", team.id);
            if recovery.is_ok() {
                println!(
                    "RESULT AFTER RECOVERY {}",
                    lead.await_input_line(BODY).await.is_ok()
                );
            }
            let after = lead
                .invoke(
                    &["task", "read", &task, "--history", "--team", &team.id],
                    None,
                )
                .await;
            println!(
                "RESULT READ AFTER RECOVERY {}",
                after
                    .as_ref()
                    .is_ok_and(|value| has_result(value, &report_id, &task, BODY))
            );
            if let Err(error) = after {
                println!("RESULT READ AFTER RECOVERY ERROR {error}");
            }
        }
        let health = team.check(&mut lead, &mut reviewer).await;
        let count = lead
            .inputs()?
            .iter()
            .flat_map(|text| text.lines())
            .filter(|line| *line == BODY)
            .count();
        println!("RESULT INPUT COUNT {count}");
        lead.stop().await?;
        reviewer.stop().await?;

        if resumed? != session {
            return Err(io::Error::other(
                "the coordinator did not reopen the original conversation",
            )
            .into());
        }
        if listed? != "result_submitted" || !exact {
            return Err(
                io::Error::other("the coordinator could not discover the recorded Result").into(),
            );
        }
        health?;
        received?;
        if count != 1 {
            return Err(io::Error::other(format!(
                "the Result entered the conversation {count} times"
            ))
            .into());
        }
        Ok(())
    }
    .await;
    let delivery = format!("delivery:{report_id}");
    for line in std::fs::read_to_string(worker_log)?
        .lines()
        .filter(|line| line.contains(&delivery))
    {
        println!("{line}");
    }
    outcome
}

async fn reopened_target(member: &mut Member, old_target: &str, retained: bool) -> String {
    let observed: Result<String> =
        async {
            let output = member.invoke(&["pane", "list"], None).await?;
            let rows = crate::world::departure::target_rows(&output)?;
            let process_label = format!(" ({})", member.provider_pid()?);
            let row = rows.iter().find(|row| {
                if retained {
                    row["target_id"] == old_target
                } else {
                    row["is_self"] == true
                        || row["label"]
                            .as_str()
                            .is_some_and(|label| label.ends_with(&process_label))
                }
            });
            Ok(string(
                &row.ok_or_else(|| std::io::Error::other("reopened target absent from pane list"))?
                    ["target_id"],
            )?
            .to_owned())
        }
        .await;
    observed.unwrap_or_else(|error| {
        println!("REOPEN TARGET UNVERIFIED {error}");
        "<unverified>".to_owned()
    })
}

fn has_result(value: &serde_json::Value, id: &str, task: &str, body: &str) -> bool {
    value["result"]["reports"]
        .as_array()
        .is_some_and(|reports| {
            reports
                .iter()
                .filter(|report| {
                    report["report_id"] == id
                        && report["task_id"] == task
                        && report["kind"] == "result"
                        && report["body"] == body
                })
                .count()
                == 1
        })
}

/// Resume a seated Member in a different terminal before its Worker starts again.
pub async fn resume_with_worker_stopped(
    world: &mut World,
    coordinator: &Provider,
    recipient: &Provider,
) -> Result<()> {
    use crate::world::departure::{ready_target, wait_for_departure};
    use std::io;

    let terminal = world.retained_terminal("member").await?;
    let mut lead = coordinator.start(world, "lead").await?;
    let mut reviewer = recipient
        .start_on(world, "reviewer", terminal.duplicate()?)
        .await?;
    let original = ready_target(world, &mut reviewer).await?;
    let mut team = seat(world, recipient, &mut lead, &mut reviewer).await?;
    let conversation = reviewer.control_session_id()?;
    let summary = "Task retained across the Worker's absence";
    let task = create::issue(&mut lead, &team.recipient(), summary).await?;
    crate::team::await_task_delivery(&mut lead, &reviewer, &team.id, &task, summary).await?;
    reviewer.await_turn_after(summary).await?;

    world.stop_worker_for_restart().await?;
    println!("WORKER STOPPED before closing {original}");
    terminal.request_agent_exit()?;
    reviewer.await_terminal_exit().await?;
    terminal.close_retained().await?;
    println!("OLD TERMINAL CLOSED while Worker was stopped");

    let mut reviewer = recipient
        .resume(world, "reviewer", None, &conversation.to_string())
        .await?;
    println!("NEW TERMINAL STARTED with resume before starting Worker");
    world.start_worker().await?;
    let destination = ready_target(world, &mut reviewer).await?;
    assert_eq!(
        reviewer.control_session_id()?,
        conversation,
        "the resumed conversation"
    );
    assert_ne!(original, destination, "separate observed terminals");
    wait_for_departure(&mut lead, world.deadline.at(), &original).await?;

    let roster = lead.invoke(&["team", "show", &team.id], None).await?;
    let rows = &roster["result"]["contexts"][0]["result"]["member_overview"]["members"];
    let seat = rows
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["member_id"] == team.reviewer))
        .ok_or_else(|| io::Error::other("Team status omitted the original Member"))?;
    let shown = reviewer
        .invoke(&["member", "show", "--team", &team.id], None)
        .await;
    println!(
        "MEMBER AFTER RESTART seat={} old={original} resumed={destination} proof={shown:?}",
        seat["seat"]["pane_id"]
    );
    assert_eq!(
        seat["seat"]["pane_id"], destination,
        "the original seat should follow the conversation"
    );
    shown?;
    report(
        &mut reviewer,
        &task,
        "progress",
        "The reopened Member retained its Task.",
    )
    .await?;
    team.check(&mut lead, &mut reviewer).await?;
    lead.stop().await?;
    reviewer.stop().await
}

async fn reopen_member(
    world: &World,
    coordinator: &Provider,
    recipient: &Provider,
    retain: bool,
) -> Result<()> {
    use crate::world::departure::{ready_target, send, wait_for_departure};
    const BODY: &str = "Message recorded while the reviewer terminal was closed.";
    let terminal = world.retained_terminal("member").await?;
    let mut lead = coordinator.start(world, "lead").await?;
    let mut reviewer = recipient
        .start_on(world, "reviewer", terminal.duplicate()?)
        .await?;
    let old_target = ready_target(world, &mut reviewer).await?;
    let mut team = seat(world, recipient, &mut lead, &mut reviewer).await?;
    let shown = reviewer.invoke(&["member", "show"], None).await?;
    let session = reviewer.control_session_id()?;
    println!("MEMBER BEFORE {shown}");
    terminal.request_agent_exit()?;
    reviewer.await_terminal_exit().await?;
    wait_for_departure(&mut lead, world.deadline.at(), &old_target).await?;
    println!("MEMBER CLOSED {old_target} {session} {:?}", terminal.tty()?);
    if recipient.terminal_agent() == "codex" {
        let args = [
            "member",
            "move",
            &team.reviewer,
            "--fresh",
            "--team",
            &team.id,
        ];
        let refusal = lead
            .expect_failure(&args, "managed_parent_unavailable")
            .await?;
        let text = refusal.to_string();
        assert!(
            text.contains("azami member delete") && text.contains("azami member add"),
            "{refusal}"
        );
        println!("CODEX FRESH REFUSED {refusal}");
    }
    let message = send(&mut lead, &team.id, &team.reviewer, BODY).await?;
    println!("MEMBER MESSAGE RECORDED {message}");
    let mut reviewer = recipient
        .resume(
            world,
            "reviewer",
            if retain {
                Some(terminal.duplicate()?)
            } else {
                None
            },
            &session.to_string(),
        )
        .await?;
    let received = reviewer.await_input_line(BODY).await;
    let shown = reviewer.invoke(&["member", "show"], None).await;
    let resumed = reviewer.control_session_id()?;
    let new_target = reopened_target(&mut reviewer, &old_target, retain).await;
    println!(
        "MEMBER REOPEN target={new_target} retained={retain} conversation={resumed} show={shown:?}"
    );
    let health = team.check(&mut lead, &mut reviewer).await;
    let count = reviewer
        .inputs()?
        .iter()
        .flat_map(|text| text.lines())
        .filter(|line| *line == BODY)
        .count();
    println!("MEMBER MESSAGE INPUT COUNT {count}");
    lead.stop().await?;
    reviewer.stop().await?;
    assert_eq!(resumed, session);
    health?;
    received?;
    assert_eq!(count, 1);
    Ok(())
}
