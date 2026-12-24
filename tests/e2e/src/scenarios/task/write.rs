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
    assert!(lead.has_input_line(progress)?);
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
    let mut lead = coordinator.start(world, "closed-coordinator").await?;
    let mut reviewer = recipient.start(world, "reviewer").await?;
    let old_target = ready_target(world, &mut lead).await?;
    let mut team = seat(world, recipient, &mut lead, &mut reviewer).await?;
    let task = create::issue(&mut lead, &team.recipient(), SUMMARY).await?;
    crate::team::await_task_delivery(&mut lead, &reviewer, &team.id, &task, SUMMARY).await?;
    let session = lead.control_session_id()?;

    lead.close_terminal().await?;
    wait_for_departure(&mut reviewer, world.deadline, &old_target).await?;
    println!("COORDINATOR CLOSED {old_target} {session}");
    let report_id = report(&mut reviewer, &task, "result", BODY).await?;
    println!("RESULT RECORDED WHILE CLOSED {report_id}");
    let outcome = async {
        let mut lead = coordinator
            .resume(world, "closed-coordinator", None, &session.to_string())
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
        let exact = read.as_ref().is_ok_and(|read| {
            read["result"]["reports"].as_array().is_some_and(|reports| {
                reports
                    .iter()
                    .filter(|report| {
                        report["report_id"] == report_id
                            && report["task_id"] == task
                            && report["kind"] == "result"
                            && report["body"] == BODY
                    })
                    .count()
                    == 1
            })
        });
        println!("COORDINATOR TASK READ {exact}");
        if let Err(error) = read {
            println!("COORDINATOR TASK READ ERROR {error}");
        }

        let resumed = lead.control_session_id();
        println!("COORDINATOR RESUMED {resumed:?}");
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
