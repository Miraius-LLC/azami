//! Build, reject, close, and rebuild a Team in ordinary terminals.

use std::io;

use crate::counts::{NEIGHBOR_TEAMS, REBUILD_ROUNDS};

use crate::{Member, Result, World, providers::Provider, world::formation::SeatedTeam};

async fn reject_second_create(
    team: &SeatedTeam,
    lead: &mut Member,
    current_name: &str,
    attempted_name: &str,
    task: &str,
) -> Result<()> {
    let report = lead
        .expect_failure(
            &["team", "create", attempted_name],
            "team_create_window_seated",
        )
        .await?;
    assert!(
        report["message"]
            .as_str()
            .is_some_and(|message| message.contains(current_name) && message.contains("lead")),
        "{report}"
    );
    assert_eq!(
        report["next_commands"][0],
        format!("azami team create {attempted_name}"),
        "{report}"
    );
    let list = lead
        .invoke(&["task", "list", "--team", &team.id], None)
        .await?;
    let context = &list["result"]["contexts"][0];
    assert_eq!(context["actor"]["team_id"], team.id, "{list}");
    assert_eq!(context["actor"]["member_id"], "lead", "{list}");
    let tasks = context["result"]["entries"]
        .as_array()
        .ok_or_else(|| io::Error::other(format!("missing Task list: {list}")))?;
    assert!(
        tasks
            .iter()
            .any(|row| row["task_id"] == task && row["status"] == "open"),
        "{list}"
    );
    Ok(())
}

pub async fn exercises(world: &World, coordinator: &Provider, member: &Provider) -> Result<()> {
    println!("RUN J1 compose, close, and rebuild with a neighboring Team");
    let neighbor_node = world.join_node().await?;
    if neighbor_node.is_none() {
        println!("SKIP cross-Node Team discovery: this fixture enrolls only one Worker");
    }
    let neighbor_world = neighbor_node.as_ref().unwrap_or(world);
    let mut neighboring = [
        member.start(neighbor_world, "neighbor-a").await?,
        coordinator.start(neighbor_world, "neighbor-b").await?,
        member.start(neighbor_world, "neighbor-c").await?,
    ];
    let neighbor = SeatedTeam::create(neighbor_world, &mut neighboring, "neighboring").await?;
    let neighboring_teams: [&str; NEIGHBOR_TEAMS] = [&neighbor.id];
    let mut windows = [
        coordinator.start(world, "team-a").await?,
        member.start(world, "team-b").await?,
        member.start(world, "team-c").await?,
    ];
    const PRE_REOPEN_INPUT: &str = "Team rebuild fixture: body for the previous lead conversation.";
    let mut previous = Vec::new();
    for round in 1..=REBUILD_ROUNDS {
        let team = SeatedTeam::create(world, &mut windows, "rebuilding").await?;
        assert!(
            !previous.contains(&team.id),
            "Team ID was reused: {}",
            team.id
        );
        let pending = if round == 1 {
            println!("RUN J2 reject a second creation while work is open");
            let [lead, reviewer, ..] = &mut windows;
            let summary = "Keep this task open across the rejected Team creation.";
            let task = lead
                .invoke(
                    &[
                        "task",
                        "create",
                        &team.reviewer_id,
                        "--team",
                        &team.id,
                        "--summary",
                        summary,
                    ],
                    None,
                )
                .await?;
            let id = task["result"]["task_id"]
                .as_str()
                .ok_or_else(|| io::Error::other(format!("missing Task ID: {task}")))?;
            crate::team::await_task_delivery(lead, reviewer, &team.id, id, summary).await?;
            reject_second_create(&team, lead, "rebuilding", "second-team", id).await?;
            Some(id.to_owned())
        } else {
            None
        };
        if let Some(task) = pending {
            let [lead, reviewer, ..] = &mut windows;
            let result = "The task survived the rejected Team creation.";
            reviewer
                .invoke(
                    &[
                        "task", "write", &task, "--kind", "result", "--team", &team.id,
                    ],
                    Some(result),
                )
                .await?;
            lead.await_input_line(result).await?;
            lead.invoke(&["task", "close", &task, "--team", &team.id], None)
                .await?;
        }
        team.check_alive(
            &mut windows,
            &neighboring,
            &neighboring_teams,
            &previous,
            &[],
        )
        .await?;
        if round == REBUILD_ROUNDS && world.reopen_unavailable_reason().is_none() {
            let [lead, reviewer, ..] = &mut windows;
            reviewer.sends_to("lead", PRE_REOPEN_INPUT).await?;
            lead.conversation_shows_once(PRE_REOPEN_INPUT).await?;
        }
        team.close(&mut windows).await?;
        previous.push(team.id);
        if round + 1 == REBUILD_ROUNDS {
            println!("PASS J2 rejected creation, retained the active Team, and rebuilt it");
        }
    }
    println!("PASS J1 rebuilt the Team {REBUILD_ROUNDS} times in the same conversations");

    if let Some(reason) = world.reopen_unavailable_reason() {
        println!("SKIP J3: {reason}");
        for window in windows.into_iter().chain(neighboring) {
            window.stop().await?;
        }
        if let Some(node) = neighbor_node {
            node.finish().await?;
        }
        return Ok(());
    }
    println!("RUN J3 reopen the coordinator in the same terminal");
    let [lead, reviewer, verifier] = windows;
    let previous_session = lead.session_id().map(str::to_owned);
    let terminal = lead.end_agent().await?;
    let restarted = coordinator
        .reopen(world, "team-a-reopened", terminal)
        .await?;
    assert_ne!(restarted.session_id(), previous_session.as_deref());
    let mut windows = [restarted, reviewer, verifier];
    let fresh = SeatedTeam::create(world, &mut windows, "rebuilding").await?;
    assert!(
        !previous.contains(&fresh.id),
        "Team ID was reused: {}",
        fresh.id
    );
    fresh
        .check_alive(
            &mut windows,
            &neighboring,
            &neighboring_teams,
            &[],
            &[PRE_REOPEN_INPUT],
        )
        .await?;
    fresh.close(&mut windows).await?;
    neighbor
        .check_alive(&mut neighboring, &windows, &[], &[], &[])
        .await?;
    println!("PASS J3 rebuilt after reopening the agent and verified the neighboring Team");

    for window in windows.into_iter().chain(neighboring) {
        window.stop().await?;
    }
    if let Some(node) = neighbor_node {
        node.finish().await?;
    }
    Ok(())
}
