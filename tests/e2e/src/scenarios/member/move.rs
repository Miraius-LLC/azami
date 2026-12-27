use std::path::Path;

use crate::world::{departure::*, formation::SeatedTeam};
use crate::{
    Member, Result, World,
    providers::{HeldTurn, Provider},
};

pub(crate) async fn fresh_codex(
    binary: &Path,
    peer: &Path,
    coordinator: &Provider,
    codex: &Provider,
) -> Result<()> {
    assert_eq!(codex.name, "Codex");
    let mut world = match crate::world::AgentMode::selected()? {
        crate::world::AgentMode::Real => World::start_real(binary, peer).await?,
        crate::world::AgentMode::Substitute => World::start(binary, peer).await?,
    };
    world.start_worker().await?;
    let mut windows = [
        coordinator.start(&world, "lead").await?,
        codex.start(&world, "reviewer").await?,
        codex.start(&world, "verifier").await?,
    ];
    let team = SeatedTeam::create(&world, &mut windows, "fresh-codex").await?;
    let checked = if world.agents() == crate::world::AgentMode::Real {
        verify_real_fresh_codex_move(&world, &mut windows, team, true, async || {
            let path = world.root().join("reviewer/terminal.log");
            Ok(std::fs::read_to_string(path)?.contains("Codex exited. Press Ctrl+C"))
        })
        .await
    } else {
        return verify_fresh_codex_move(&world, windows, team)
            .await
            .and(world.finish().await);
    };
    for window in windows {
        window.stop().await?;
    }
    checked.and(world.finish().await)
}

/// Check the real Codex guardian and the replacement seat through the public CLI.
pub async fn verify_real_fresh_codex_move(
    world: &World,
    windows: &mut [Member; 3],
    mut team: SeatedTeam,
    check_open_task: bool,
    mut guardian_waiting: impl AsyncFnMut() -> Result<bool>,
) -> Result<()> {
    let [lead, reviewer, _] = windows;
    let pane = own_pane(reviewer, &team.id, &team.reviewer_id).await?;
    reviewer.submit_real_terminal_input("/exit").await?;
    tokio::time::timeout_at(world.deadline.at(), async {
        let mut observation = tokio::time::interval(std::time::Duration::from_millis(20));
        while !guardian_waiting().await? {
            observation.tick().await;
        }
        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
    })
    .await??;
    let request = [
        "member",
        "move",
        &team.reviewer_id,
        "--fresh",
        "--team",
        &team.id,
    ];
    if check_open_task {
        let task = crate::scenarios::task::create::issue(
            lead,
            &format!("id={}", team.reviewer_id),
            "Keep this Task open for the fresh move control.",
        )
        .await?;
        lead.expect_failure(&request, "managed_restart_work_unresolved")
            .await?;
        println!("PASS an open Task refused the fresh move");
        lead.invoke(&["task", "cancel", &task, "--team", &team.id], None)
            .await?;
    }
    let start = lead.invoke(&request, None).await?;
    let command = start["result"]["command_id"]
        .as_str()
        .ok_or("missing Command ID")?;
    let status = tokio::time::timeout_at(world.deadline.at(), async {
        loop {
            let status = lead
                .invoke(
                    &[
                        "member",
                        "move",
                        &team.reviewer_id,
                        "--fresh",
                        "--command-id",
                        command,
                        "--team",
                        &team.id,
                    ],
                    None,
                )
                .await?;
            if !matches!(
                status["result"]["phase"].as_str(),
                Some("reserved" | "claimed")
            ) {
                return Ok::<_, Box<dyn std::error::Error + Send + Sync>>(status);
            }
        }
    })
    .await??;
    assert_eq!(status["result"]["phase"], "seated", "{status}");
    let successor = status["result"]["successor_member_id"]
        .as_str()
        .ok_or("missing successor Member")?
        .to_owned();
    assert_ne!(successor, team.reviewer_id);
    assert_eq!(own_pane(reviewer, &team.id, &successor).await?, pane);
    println!("PASS real Codex fresh move kept the pane and assigned a new Member");
    team.reviewer_id = successor;
    team.check_alive(windows, &[], &[], &[], &[]).await
}

/// Verify the dedicated Codex restart from an already formed Team.
pub async fn verify_fresh_codex_move(
    world: &World,
    windows: [Member; 3],
    team: SeatedTeam,
) -> Result<()> {
    let [mut lead, mut reviewer, mut verifier] = windows;
    let checked = async {
        let pane = own_pane(&mut reviewer, &team.id, &team.reviewer_id).await?;
        let move_reviewer = [
            "member",
            "move",
            &team.reviewer_id,
            "--fresh",
            "--team",
            &team.id,
        ];
        let unprivileged = verifier.invoke_failure(&move_reviewer, None).await?;
        assert!(
            matches!(
                unprivileged["code"].as_str(),
                Some("run_actor_required" | "team_actor_required")
            ),
            "{unprivileged}"
        );

        let task = crate::scenarios::task::create::issue(
            &mut lead,
            &format!("id={}", team.verifier_id),
            "Keep the verifier's Task open.",
        )
        .await?;
        lead.expect_failure(
            &[
                "member",
                "move",
                &team.verifier_id,
                "--fresh",
                "--team",
                &team.id,
            ],
            "managed_restart_work_unresolved",
        )
        .await?;
        lead.invoke(&["task", "cancel", &task, "--team", &team.id], None)
            .await?;

        reviewer.exit_substitute().await?;
        let session = reviewer.prepare_substitute_successor()?;
        let moved = lead.invoke(&move_reviewer, None).await?;
        let command = moved["result"]["command_id"]
            .as_str()
            .ok_or("fresh move command ID missing")?;
        reviewer.reconnect_substitute(session).await?;
        let status = tokio::time::timeout_at(world.deadline.at(), async {
            loop {
                let status = lead
                    .invoke(
                        &[
                            "member",
                            "move",
                            &team.reviewer_id,
                            "--fresh",
                            "--command-id",
                            command,
                            "--team",
                            &team.id,
                        ],
                        None,
                    )
                    .await?;
                match status["result"]["phase"].as_str() {
                    Some("reserved" | "claimed") => tokio::task::yield_now().await,
                    _ => break Ok::<_, Box<dyn std::error::Error + Send + Sync>>(status),
                }
            }
        })
        .await??;
        let successor = status["result"]["successor_member_id"]
            .as_str()
            .filter(|id| !id.is_empty() && *id != team.reviewer_id)
            .ok_or_else(|| {
                std::io::Error::other(format!("fresh move did not seat a successor: {status}"))
            })?;
        assert_eq!(status["result"]["phase"], "seated", "{status}");
        assert_eq!(own_pane(&mut reviewer, &team.id, successor).await?, pane);
        println!("Fresh move seated {successor} after the previous Codex exited");
        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(successor.to_owned())
    }
    .await;
    let mut windows = [lead, reviewer, verifier];
    let checked = match checked {
        Ok(reviewer_id) => {
            SeatedTeam {
                reviewer_id,
                ..team
            }
            .check_alive(&mut windows, &[], &[], &[], &[])
            .await
        }
        Err(error) => Err(error),
    };
    for window in windows {
        window.stop().await?;
    }
    checked
}

pub(crate) async fn run(
    binary: &Path,
    peer: &Path,
    sender: &Provider,
    receiver: &Provider,
) -> Result<()> {
    let Fixture {
        world,
        mut a,
        b,
        c,
        verifier,
        neighbor,
        team,
        original,
        pane,
        before,
        pending,
        ..
    } = Fixture::start(binary, peer, sender, receiver).await?;
    b.close_terminal().await?;
    wait_for_departure(&mut a, world.deadline.at(), &pane).await?;
    let pending_before_move = waiting(&mut a, &team, &original, &pending).await;

    let mut next = sender.start(&world, "next").await?;
    let destination = ready_target(&world, &mut next).await?;
    assert_unseated(&mut next).await?;
    assert!(!next.has_input_line(PENDING)?);
    a.invoke(
        &["member", "move", &original, &destination, "--team", &team],
        None,
    )
    .await?;
    assert_eq!(own_pane(&mut next, &team, &original).await?, destination);
    recorded(&mut next, &team, &before, BEFORE).await?;
    recorded(&mut next, &team, &pending, PENDING).await?;
    let outcome = match pending_before_move {
        Ok(()) => {
            async {
                next.conversation_shows_once(PENDING).await?;
                confirm_delivery(&mut a, &team, &original, &pending).await
            }
            .await
        }
        Err(error) => Err(error),
    };
    assert!(!next.has_input_line(BEFORE)?);
    let active = SeatedTeam {
        id: team,
        reviewer_id: original,
        verifier_id: verifier,
    };
    let team_check = neighbor.verify(world, [a, next, c], active, &[]).await;
    outcome.and(team_check)
}

#[derive(Clone, Copy, Debug)]
enum Incident {
    Live,
    ExitWithPending,
    SendWhileAbsent,
    Accepted,
    ReplyLost,
}

pub(crate) async fn replace_agents(
    binary: &Path,
    peer: &Path,
    coordinator: &Provider,
    source: &Provider,
    destination: &Provider,
) -> Result<()> {
    let mut clean = true;
    for incident in [
        Incident::Live,
        Incident::ExitWithPending,
        Incident::SendWhileAbsent,
        Incident::Accepted,
        Incident::ReplyLost,
    ] {
        let case = format!(
            "agent replacement {:?} {} -> {}",
            incident, source.name, destination.name
        );
        if matches!(incident, Incident::ReplyLost) && !source.holds_turn() {
            crate::trace::Signal::begin(&case).missing();
            println!("INCONCLUSIVE {case}: the source does not have a queue acceptance reply");
            continue;
        }
        println!("RUN {case}");
        match replace_agent(binary, peer, coordinator, source, destination, incident).await {
            Ok(()) => println!("PASS {case}"),
            Err(error) => {
                clean = false;
                eprintln!("FAIL {case}: {error}");
            }
        }
    }
    require(
        clean,
        "agent replacement did not meet the expected behavior",
    )
}

async fn replace_agent(
    binary: &Path,
    peer: &Path,
    coordinator: &Provider,
    source: &Provider,
    destination: &Provider,
    incident: Incident,
) -> Result<()> {
    let mut world = World::start(binary, peer).await?;
    world.start_worker().await?;
    let lost_reply = matches!(incident, Incident::ReplyLost);
    let keep_original = matches!(incident, Incident::Accepted | Incident::ReplyLost);
    let (old, held) = if lost_reply {
        let (old, turn) = source
            .start_with_lost_queue_reply(&world, "old", MESSAGE)
            .await?;
        (old, Some(turn))
    } else if keep_original && source.holds_turn() {
        let (old, turn) = source.start_with_held_turn(&world, "old", MESSAGE).await?;
        (old, Some(turn))
    } else {
        (source.start(&world, "old").await?, None)
    };
    let mut windows = [
        coordinator.start(&world, "lead").await?,
        old,
        source.start(&world, "observer").await?,
    ];
    let team = SeatedTeam::create(&world, &mut windows, "replacement").await?;
    let checked = check_replacement(
        &world,
        windows,
        team,
        incident,
        held,
        Destination::Ordinary(destination),
    )
    .await;
    let finished = world.finish().await;
    checked.and(finished)
}

const MESSAGE: &str = "Replacement fixture: Message awaiting first input.";

enum Destination<'a> {
    Ordinary(&'a Provider),
    External {
        member: Box<Member>,
        label: String,
        pane: String,
    },
}

/// Move active work to an already published replacement in an external terminal.
pub async fn replace_live_agent(
    world: &World,
    windows: [Member; 3],
    team: SeatedTeam,
    replacement: Member,
    label: String,
    pane: String,
) -> Result<()> {
    check_replacement(
        world,
        windows,
        team,
        Incident::Live,
        None,
        Destination::External {
            member: Box::new(replacement),
            label,
            pane,
        },
    )
    .await
}

async fn check_replacement(
    world: &World,
    windows: [Member; 3],
    team: SeatedTeam,
    incident: Incident,
    held: Option<Box<dyn HeldTurn>>,
    destination: Destination<'_>,
) -> Result<()> {
    use crate::providers::has_task_input;
    use crate::scenarios::task::{create, list, write};
    const ACTIVE: &str = "Replacement fixture: Task already underway.";
    const WAITING: &str = "Replacement fixture: Task awaiting first input.";
    const PROGRESS: &str = "Replacement fixture: original agent started work.";
    const REPORT: &str = "Replacement fixture: replacement finished the same Task.";

    let lost_reply = matches!(incident, Incident::ReplyLost);
    let keep_original = matches!(incident, Incident::Accepted | Incident::ReplyLost);
    let [mut lead, mut old, observer] = windows;
    let id = &team.id;
    let member = &team.reviewer_id;
    let recipient = format!("id={member}");
    let old_target = own_pane(&mut old, id, member).await?;
    let active = if held.is_none() {
        let task = create::issue(&mut lead, &recipient, ACTIVE).await?;
        old.await_task_input(&task, ACTIVE).await?;
        write::report(&mut old, &task, "progress", PROGRESS).await?;
        println!("EVIDENCE original Task entered and Progress recorded");
        Some(task)
    } else {
        None
    };

    if matches!(incident, Incident::SendWhileAbsent) {
        old.end_conversation().await?;
        wait_for_departure(&mut lead, world.deadline.at(), &old_target).await?;
    }
    // Park the endpoint without ending the conversation so pending input is
    // distinct from the Task already started by the original agent.
    let paused = if matches!(
        incident,
        Incident::SendWhileAbsent | Incident::Accepted | Incident::ReplyLost
    ) {
        None
    } else {
        Some(old.pause_delivery()?)
    };
    let message = send(&mut lead, id, member, MESSAGE).await?;
    if let Some(turn) = &held {
        let signal = crate::trace::Signal::begin("old queue submission");
        turn.wait_for_queue().await?;
        signal.seen(if lost_reply {
            "queued and acceptance reply connection closed"
        } else {
            "queued"
        });
        require(
            !old.has_input_line(MESSAGE)?,
            "queued Message entered the held turn",
        )?;
        println!("EVIDENCE old provider accepted the Message into its queue");
    } else if keep_original {
        old.await_input_line(MESSAGE).await?;
        confirm_delivery(&mut lead, id, member, &message).await?;
        println!("EVIDENCE old provider accepted the Message and entered it once");
    }
    if keep_original {
        old.end_conversation().await?;
        wait_for_departure(&mut lead, world.deadline.at(), &old_target).await?;
    }
    let waiting_task = create::issue(&mut lead, &recipient, WAITING).await?;
    if matches!(incident, Incident::ExitWithPending) {
        old.end_conversation().await?;
        wait_for_departure(&mut lead, world.deadline.at(), &old_target).await?;
    }
    let view = team_status(&mut lead, id).await?;
    let original_seat = member_rows(&view).find(|row| row["member_id"] == *member);
    require(
        original_seat.is_some_and(|row| row["seat"]["pane_id"] == old_target),
        "original Member and seat disappeared before move",
    )?;
    let observed = original_seat.and_then(|row| row.get("observation"));
    println!("EVIDENCE sender observation {observed:?}");
    let sent = message_receipt(&mut lead, id, member, &message).await?;
    let tasks = list::get(&mut lead, false).await?;
    let waiting_task_row = list::entry(&tasks, &waiting_task)?;
    println!("EVIDENCE waiting Message {sent}; waiting Task {waiting_task_row}");

    let (mut next, next_target, selector) = match destination {
        Destination::Ordinary(provider) => {
            let mut next = provider.start(world, "next").await?;
            let target = ready_target(world, &mut next).await?;
            (next, target.clone(), target)
        }
        Destination::External {
            member,
            label,
            pane,
        } => (*member, pane, label),
    };
    assert_unseated(&mut next).await?;
    let moved = lead
        .invoke(&["member", "move", member, &selector, "--team", id], None)
        .await;
    let mut final_windows = [lead, next, observer];
    let [lead, next, ..] = &mut final_windows;
    let outcome = async {
        moved?;
        require(
            own_pane(next, id, member).await? == next_target,
            "move did not preserve the seat",
        )?;
        if let (Incident::Live, Some(paused)) = (incident, paused) {
            paused.resume()?;
        }

        let listed = list::get(next, false).await?;
        for task in active.iter().chain([&waiting_task]) {
            require(
                list::entry(&listed, task)?["assignee_member_id"] == *member,
                "replacement cannot read the original Task under the same Member",
            )?;
        }
        println!("EVIDENCE replacement listed the original assigned Tasks");
        let message_input = if keep_original {
            require(
                !next.has_input_line(MESSAGE)?,
                "accepted Message re-entered the new conversation",
            )
        } else {
            next.await_input_line(MESSAGE).await
        };
        let task_input = next.await_task_input(&waiting_task, WAITING).await;
        println!("EVIDENCE pending Message {message_input:?}; pending Task {task_input:?}");
        message_input.and(task_input)?;
        write::report(
            next,
            active.as_ref().unwrap_or(&waiting_task),
            "result",
            REPORT,
        )
        .await?;
        println!("EVIDENCE replacement recorded Result under the original Member");
        if keep_original {
            Ok(())
        } else {
            confirm_delivery(lead, id, member, &message).await
        }
    }
    .await;

    let common = team
        .check_alive(&mut final_windows, &[], &[], &[], &[])
        .await;
    if let Err(error) = &common {
        eprintln!("EVIDENCE common Team check: {error}");
    }
    let [lead, next, _] = &mut final_windows;
    let isolated = async {
        require(
            old.has_input_line(MESSAGE)? == (keep_original && held.is_none())
                && !has_task_input(&old, &waiting_task, WAITING)?,
            "original conversation input counts differ from the acceptance evidence",
        )?;
        println!(
            "EVIDENCE original Message inputs: {}; original pending Task inputs: 0",
            usize::from(keep_original && held.is_none())
        );
        if let Some(active) = &active {
            require(
                !has_task_input(next, active, ACTIVE)?,
                "already-started Task was entered again",
            )?;
        }
        if outcome.is_ok() {
            require(
                next.has_input_line(MESSAGE)? != keep_original
                    && has_task_input(next, &waiting_task, WAITING)?,
                "pending payload counts changed after the Team check",
            )?;
        }
        if !matches!(incident, Incident::Live) {
            require(
                observed.is_some_and(|view| view["availability"] == "unavailable"),
                "sender did not see the original agent as unavailable",
            )?;
            if !keep_original {
                require(
                    sent["reason"]
                        .as_str()
                        .is_some_and(|reason| !reason.is_empty()),
                    "sender did not see a reason why the Message was waiting",
                )?;
            }
        }
        if keep_original {
            let settled = message_receipt(lead, id, member, &message).await?;
            println!("EVIDENCE {incident:?} Message sender view after move: {settled}");
            let evidence = crate::trace::Signal::begin("sender view for the original attempt");
            let stage = settled["delivery_stage"].as_str();
            let keeps_evidence = if lost_reply {
                matches!(stage, Some("unknown" | "awaiting_confirmation"))
                    || settled["reason"] == "codex_queued"
            } else {
                matches!(stage, Some("handed_off" | "started"))
                    || (held.is_some()
                        && matches!(stage, Some("waiting" | "awaiting_confirmation"))
                        && settled["reason"] == "codex_queued")
            };
            if !keeps_evidence {
                evidence.product_failed(
                    "the sender lost the original attempt state after the seat moved",
                );
            } else {
                evidence.seen(stage.unwrap_or(""));
            }
            require(
                keeps_evidence,
                "sender lost the original attempt state after the seat moved",
            )?;
        } else {
            require(
                sent["delivery_stage"] == "waiting",
                "sender did not see the pending Message waiting",
            )?;
        }
        Ok(())
    }
    .await;
    if let Err(error) = &isolated {
        eprintln!("EVIDENCE input isolation or waiting state: {error}");
    }
    for window in final_windows.into_iter().chain([old]) {
        window.stop().await?;
    }
    outcome.and(common).and(isolated)
}

fn require(condition: bool, failure: &str) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(std::io::Error::other(failure).into())
    }
}

pub(crate) async fn resume_elsewhere(
    binary: &Path,
    peer: &Path,
    source: &Provider,
    coordinator: &Provider,
) -> Result<()> {
    const MESSAGE: &str = "Resumed elsewhere: Message sent while the original terminal was closed.";

    let case = format!(
        "same conversation in a different terminal ({})",
        source.name
    );
    println!("RUN {case}");
    let mut world = crate::World::start(binary, peer).await?;
    world.start_worker().await?;
    let mut windows = [
        coordinator.start(&world, "lead").await?,
        source.start(&world, "original").await?,
        source.start(&world, "observer").await?,
    ];
    let team = SeatedTeam::create(&world, &mut windows, "resume-elsewhere").await?;
    let [mut lead, mut old, observer] = windows;
    let session = old
        .session_id()
        .ok_or_else(|| {
            std::io::Error::other("the fixture did not identify the original conversation")
        })?
        .to_owned();
    let old_target = own_pane(&mut old, &team.id, &team.reviewer_id).await?;
    old.close_terminal().await?;
    wait_for_departure(&mut lead, world.deadline.at(), &old_target).await?;

    let message = send(&mut lead, &team.id, &team.reviewer_id, MESSAGE).await?;
    let was_waiting = waiting(&mut lead, &team.id, &team.reviewer_id, &message).await;
    let mut next = source.resume(&world, "resumed", None, &session).await?;
    let outcome = async {
        require(
            next.session_id() == Some(session.as_str()),
            "the fixture did not resume the saved conversation",
        )?;
        let new_target = ready_target(&world, &mut next).await?;
        require(
            new_target != old_target,
            "the fixture reused the original terminal",
        )?;
        let signal = crate::trace::Signal::begin("resumed conversation keeps its Member seat");
        let status = team_status(&mut lead, &team.id).await?;
        let seat = member_rows(&status).find(|row| row["member_id"] == team.reviewer_id);
        let followed = seat.is_some_and(|row| row["seat"]["pane_id"] == new_target);
        if !followed {
            signal.product_failed(
                "the saved conversation was published but its Member seat did not follow",
            );
        } else {
            signal.seen(&new_target);
        }
        require(
            followed,
            "the saved conversation was published but its Member seat did not follow",
        )?;
        was_waiting?;
        next.await_input_line(MESSAGE).await?;
        confirm_delivery(&mut lead, &team.id, &team.reviewer_id, &message).await
    }
    .await;

    let mut windows = [lead, next, observer];
    let common = team.check_alive(&mut windows, &[], &[], &[], &[]).await;
    let exact = outcome.and_then(|()| {
        require(
            windows[1].has_input_line(MESSAGE)?,
            "the resumed conversation lost the waiting Message",
        )
    });
    for window in windows {
        window.stop().await?;
    }
    world.finish().await?;
    let result = exact.and(common);
    match &result {
        Ok(()) => println!("PASS {case}"),
        Err(error) => eprintln!("FAIL {case}: {error}"),
    }
    result
}
