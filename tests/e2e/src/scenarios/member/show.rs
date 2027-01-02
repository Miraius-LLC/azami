use std::{io, path::Path};

use crate::world::{departure::*, formation::SeatedTeam};
use crate::{
    Member, Result, World, counts,
    providers::{HeldTurn, Provider},
};

const HELD_BEFORE_EXIT: &str = "Input held before exit";

/// Verify the saved Member, its published pane and the original waiting Message.
pub async fn verify_reopened_member(
    coordinator: &mut Member,
    reopened: &mut Member,
    team: &str,
    member: &str,
    pane: &str,
    delivery: (&str, &str),
) -> Result<()> {
    let status = reopened
        .invoke(&["member", "show", "--team", team], None)
        .await?;
    let actor = &status["result"]["contexts"][0]["actor"];
    if actor["member_id"] != member || actor["team_id"] != team {
        return Err(std::io::Error::other(format!(
            "the reopened conversation did not show Member {member}: {status}"
        ))
        .into());
    }
    let observed = own_pane(reopened, team, member).await?;
    if observed != pane {
        return Err(std::io::Error::other(format!(
            "reopened Member {member} has pane {observed}, expected {pane}"
        ))
        .into());
    }
    let (message, body) = delivery;
    reopened.await_input_line(body).await?;
    confirm_delivery(coordinator, team, member, message).await?;
    let summary = format!("Task for the reopened Member after {message}");
    let target = format!("id={member}");
    let task = crate::scenarios::task::create::issue(coordinator, &target, &summary).await?;
    crate::team::await_task_delivery(coordinator, reopened, team, &task, &summary).await
}

pub(crate) async fn end_agent(
    binary: &Path,
    peer: &Path,
    sender: &Provider,
    receiver: &Provider,
) -> Result<()> {
    if receiver.holds_socket_input(crate::world::AgentMode::selected()?) {
        resume(binary, peer, sender, receiver, true, true).await?;
    }
    replace_agent(binary, peer, sender, receiver, receiver).await
}

pub(crate) async fn close_window(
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
        pending,
        ..
    } = Fixture::start(binary, peer, sender, receiver).await?;
    let previous_session = b.session_id().map(str::to_owned);
    b.close_terminal().await?;
    wait_for_departure(&mut a, world.deadline.at(), &pane).await?;

    let mut next = receiver.start(&world, "next").await?;
    assert_ne!(next.session_id(), previous_session.as_deref());
    assert_unseated(&mut next).await?;
    assert!(!next.has_input_line(PENDING)?);
    // A different conversation does not inherit authority simply by opening.
    a.invoke(&["member", "delete", &original, "--team", &team], None)
        .await?;
    let destination = ready_target(&world, &mut next).await?;
    let replacement = replace_member(&mut a, &team, &destination).await?;
    assert_ne!(replacement, original);
    assert_eq!(own_pane(&mut next, &team, &replacement).await?, destination);
    deliver_new(&mut a, &next, &team, &replacement).await?;
    assert!(!next.has_input_line(PENDING)?);
    let outcome = not_delivered(&mut a, &team, &original, &pending).await;
    let active = SeatedTeam {
        id: team,
        reviewer_id: replacement,
        verifier_id: verifier,
    };
    let team_check = neighbor.verify(world, [a, next, c], active, &[]).await;
    outcome.and(team_check)
}

pub(crate) async fn resume_in_same_window(
    binary: &Path,
    peer: &Path,
    sender: &Provider,
    receiver: &Provider,
) -> Result<()> {
    resume(binary, peer, sender, receiver, true, false).await
}

pub(crate) async fn resume_in_new_window(
    binary: &Path,
    peer: &Path,
    sender: &Provider,
    receiver: &Provider,
) -> Result<()> {
    resume(binary, peer, sender, receiver, false, false).await
}

/// Close the seated window and reopen its conversation while no Worker is watching.
pub(crate) async fn resume_while_worker_stopped(
    binary: &Path,
    peer: &Path,
    sender: &Provider,
    receiver: &Provider,
) -> Result<()> {
    let (mut world, [mut lead, mut original, verifier], team, _) =
        working_team(binary, peer, sender, receiver, false).await?;
    let session = original
        .session_id()
        .ok_or_else(|| io::Error::other("the original conversation has no saved ID"))?
        .to_owned();
    let seat = own_pane(&mut original, &team.id, &team.reviewer_id).await?;

    world.stop_worker().await?;
    let body = "Message sent while neither the Worker nor the window was open.";
    original.close_terminal().await?;
    let message = send(&mut lead, &team.id, &team.reviewer_id, body).await?;
    let mut reopened = receiver.resume(&world, "reopened", None, &session).await?;
    world.start_worker().await?;

    let target = ready_target(&world, &mut reopened).await?;
    assert_ne!(target, seat);
    println!("OBSERVED after the Worker restart: {seat} -> {target}");
    let delivery = verify_reopened_member(
        &mut lead,
        &mut reopened,
        &team.id,
        &team.reviewer_id,
        &target,
        (&message, body),
    )
    .await;
    if let Err(error) = &delivery {
        eprintln!("After the Worker returned: {error}");
    }
    let team_check = verify(world, [lead, reopened, verifier], team).await;
    delivery.and(team_check)
}

/// Restart the Worker while the conversation is open twice, then close the seated window.
pub(crate) async fn resume_before_restart(
    binary: &Path,
    peer: &Path,
    sender: &Provider,
    receiver: &Provider,
) -> Result<()> {
    leave_first_window(binary, peer, sender, receiver, true).await
}

/// Restart the Worker, end the agent but keep its shell, and resume in another window.
pub(crate) async fn resume_beside_shell(
    binary: &Path,
    peer: &Path,
    sender: &Provider,
    receiver: &Provider,
) -> Result<()> {
    let (mut world, [mut lead, mut original, verifier], team, _) =
        working_team(binary, peer, sender, receiver, false).await?;
    let session = original
        .session_id()
        .ok_or_else(|| io::Error::other("the original conversation has no saved ID"))?
        .to_owned();
    world.stop_worker().await?;
    world.start_worker().await?;
    let seat = ready_target(&world, &mut original).await?;
    // The list can still come from the previous Worker. A delivery needs the new one.
    let body = "Message sent after the Worker restarted.";
    send(&mut lead, &team.id, &team.reviewer_id, body).await?;
    original.conversation_shows_once(body).await?;
    let shell = original.end_agent().await?;
    wait_for_departure(&mut lead, world.deadline.at(), &seat).await?;
    let body = "Message sent while only the first window's shell was open.";
    let message = send(&mut lead, &team.id, &team.reviewer_id, body).await?;
    let mut reopened = receiver.resume(&world, "reopened", None, &session).await?;
    let target = ready_target(&world, &mut reopened).await?;
    assert_ne!(target, seat);
    let delivery = verify_reopened_member(
        &mut lead,
        &mut reopened,
        &team.id,
        &team.reviewer_id,
        &target,
        (&message, body),
    )
    .await;
    drop(shell);
    if let Err(error) = &delivery {
        eprintln!("Beside the first window's shell: {error}");
    }
    let team_check = verify(world, [lead, reopened, verifier], team).await;
    delivery.and(team_check)
}

/// Open the seated conversation in a second window before closing the first one.
pub(crate) async fn resume_before_closing(
    binary: &Path,
    peer: &Path,
    sender: &Provider,
    receiver: &Provider,
) -> Result<()> {
    leave_first_window(binary, peer, sender, receiver, false).await
}

async fn leave_first_window(
    binary: &Path,
    peer: &Path,
    sender: &Provider,
    receiver: &Provider,
    restart_worker: bool,
) -> Result<()> {
    let (mut world, [mut lead, mut original, verifier], team, _) =
        working_team(binary, peer, sender, receiver, false).await?;
    let session = original
        .session_id()
        .ok_or_else(|| io::Error::other("the original conversation has no saved ID"))?
        .to_owned();
    let seat = own_pane(&mut original, &team.id, &team.reviewer_id).await?;
    let mut second = receiver.resume(&world, "second", None, &session).await?;
    let label = format!(" ({})", second.provider_pid()?);
    let target = lead
        .await_inventory(world.deadline.at(), None, |rows| {
            rows.iter()
                .find(|row| {
                    row["label"]
                        .as_str()
                        .is_some_and(|text| text.ends_with(&label))
                })
                .and_then(|row| row["target_id"].as_str().map(str::to_owned))
        })
        .await?;
    assert_ne!(target, seat);
    if restart_worker {
        world.stop_worker().await?;
        world.start_worker().await?;
        for window in [&seat, &target] {
            lead.await_inventory(world.deadline.at(), None, |rows| {
                rows.iter()
                    .any(|row| row["target_id"].as_str() == Some(window.as_str()))
                    .then_some(())
            })
            .await?;
        }
    }
    // Another Member's delivery gives an incorrect move time to take effect.
    let body = "Message to another Member while the conversation is open twice.";
    send(&mut lead, &team.id, &team.verifier_id, body).await?;
    verifier.conversation_shows_once(body).await?;
    assert_eq!(
        own_pane(&mut lead, &team.id, &team.reviewer_id).await?,
        seat,
        "the seat left its open window"
    );

    original.close_terminal().await?;
    wait_for_departure(&mut lead, world.deadline.at(), &seat).await?;
    let body = "Message sent after the first window closed.";
    let message = send(&mut lead, &team.id, &team.reviewer_id, body).await?;
    let delivery = verify_reopened_member(
        &mut lead,
        &mut second,
        &team.id,
        &team.reviewer_id,
        &target,
        (&message, body),
    )
    .await;
    if let Err(error) = &delivery {
        eprintln!("After closing the first window: {error}");
    }
    let team_check = verify(world, [lead, second, verifier], team).await;
    delivery.and(team_check)
}

async fn resume(
    binary: &Path,
    peer: &Path,
    sender: &Provider,
    receiver: &Provider,
    same_window: bool,
    notice_only: bool,
) -> Result<()> {
    // The held stage loses a whole body. A notice reader queues only a reference.
    let hold = notice_only || (!same_window && !receiver.reads_notices());
    let (world, [mut lead, mut subject, verifier], team, held) =
        working_team(binary, peer, sender, receiver, hold).await?;
    let session = subject
        .session_id()
        .ok_or_else(|| io::Error::other("the original conversation has no saved ID"))?
        .to_owned();
    let mut target = own_pane(&mut subject, &team.id, &team.reviewer_id).await?;
    let mut delivery = Ok(());
    let mut lost_ids = Vec::new();
    if let Some(held) = held {
        let body = format!("{HELD_BEFORE_EXIT}: Message.");
        let summary = format!("{HELD_BEFORE_EXIT}: Task.");
        let message = send(&mut lead, &team.id, &team.reviewer_id, &body).await?;
        assert!(held.wait_for_queue().await?.contains(&body));
        confirm_delivery(&mut lead, &team.id, &team.reviewer_id, &message).await?;
        let target = format!("id={}", team.reviewer_id);
        let task = crate::scenarios::task::create::issue(&mut lead, &target, &summary).await?;
        assert!(held.wait_for_queue().await?.contains(&summary));
        let receipt = crate::team::wait_for_task_receipt(
            &mut lead,
            &team.id,
            &task,
            &mut world.deadline.at(),
            crate::team::TaskReceipt::RECEIVED,
        )
        .await?;
        let handoff = receipt["delivery_receipts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["stage_code"] == "received")
            .unwrap();
        lost_ids.push(format!("delivery:{message}"));
        lost_ids.push(handoff["delivery_id"].as_str().unwrap().to_owned());
        assert!(!subject.check_input_count(HELD_BEFORE_EXIT)?);
    }
    for round in 1..=counts::RESTART_ROUNDS {
        let terminal = subject.end_agent().await?;
        let terminal = if same_window {
            Some(terminal)
        } else {
            drop(terminal);
            None
        };
        wait_for_departure(&mut lead, world.deadline.at(), &target).await?;
        let notice_deadline = world
            .deadline
            .at()
            .min(tokio::time::Instant::now() + std::time::Duration::from_secs(20));
        for id in lost_ids.drain(..) {
            let text = format!("(Delivery {id})");
            lead.await_input_before(|| lead.check_input_count(&text), &text, notice_deadline)
                .await?;
        }
        if notice_only {
            drop(terminal);
            lead.stop().await?;
            verifier.stop().await?;
            return world.finish().await;
        }
        let body = format!("Message {round} sent while the saved conversation was offline.");
        let message = send(&mut lead, &team.id, &team.reviewer_id, &body).await?;
        if !same_window {
            waiting(&mut lead, &team.id, &team.reviewer_id, &message).await?;
        }
        subject = receiver
            .resume(&world, &format!("resumed-{round}"), terminal, &session)
            .await?;
        if subject.session_id() != Some(session.as_str()) {
            return Err(
                io::Error::other("the fixture did not resume the saved conversation").into(),
            );
        }
        let resumed_target = ready_target(&world, &mut subject).await?;
        if (resumed_target == target) != same_window {
            return Err(io::Error::other(format!(
                "Unexpected target after reopening: {target} -> {resumed_target}"
            ))
            .into());
        }
        target = resumed_target;
        assert!(!subject.check_input_count(HELD_BEFORE_EXIT)?);
        println!("OBSERVED reopening {round}: saved conversation is public at {target}");
        delivery = if same_window {
            observe_waiting(&mut lead, &subject, &team, &message, &body).await
        } else {
            verify_reopened_member(
                &mut lead,
                &mut subject,
                &team.id,
                &team.reviewer_id,
                &target,
                (&message, &body),
            )
            .await
        };
        if let Err(error) = &delivery {
            eprintln!("After reopening {round}: {error}");
            break;
        }
    }
    let team_check = verify(world, [lead, subject, verifier], team).await;
    delivery.and(team_check)
}

pub(crate) async fn clear_conversation(
    binary: &Path,
    peer: &Path,
    sender: &Provider,
    receiver: &Provider,
) -> Result<()> {
    let (world, [mut lead, mut subject, verifier], team, _) =
        working_team(binary, peer, sender, receiver, false).await?;
    receiver.reset_conversation(&mut subject).await?;
    // Submit after the provider reports the new session, independently of Worker publication.
    let body = "Message sent after the foreground conversation was cleared.";
    let message = send(&mut lead, &team.id, &team.reviewer_id, body).await?;
    ready_target(&world, &mut subject).await?;
    let delivery = observe_waiting(&mut lead, &subject, &team, &message, body).await;
    if let Err(error) = &delivery {
        eprintln!("After clearing the conversation: {error}");
    }
    let team_check = verify(world, [lead, subject, verifier], team).await;
    delivery.and(team_check)
}

/// End a Member's agent, then open the coordinator's kind of agent in its window.
pub(crate) async fn open_another_agent(
    binary: &Path,
    peer: &Path,
    sender: &Provider,
    receiver: &Provider,
) -> Result<()> {
    replace_agent(binary, peer, sender, receiver, sender).await
}

async fn replace_agent(
    binary: &Path,
    peer: &Path,
    sender: &Provider,
    receiver: &Provider,
    replacement: &Provider,
) -> Result<()> {
    const SUMMARY: &str = "Task delivered before the agent was replaced.";
    let (world, [mut lead, mut subject, verifier], team, _) =
        working_team(binary, peer, sender, receiver, false).await?;
    let target = ready_target(&world, &mut subject).await?;
    let previous = subject.session_id().map(str::to_owned);
    let recipient = format!("id={}", team.reviewer_id);
    let task = crate::scenarios::task::create::issue(&mut lead, &recipient, SUMMARY).await?;
    crate::team::await_task_delivery(&mut lead, &subject, &team.id, &task, SUMMARY).await?;

    let terminal = subject.end_agent().await?;
    wait_for_departure(&mut lead, world.deadline.at(), &target).await?;
    let waiting = "Message sent after the agent ended.";
    let message = send(&mut lead, &team.id, &team.reviewer_id, waiting).await?;
    let mut next = replacement.reopen(&world, "next", terminal).await?;
    assert_ne!(next.session_id(), previous.as_deref());
    ready_target(&world, &mut next).await?;
    let followed = async {
        observe_waiting(&mut lead, &next, &team, &message, waiting).await?;
        // The ended conversation already received this input.
        assert!(!crate::providers::has_task_input(&next, &task, SUMMARY)?);
        next.invoke(
            &["task", "write", &task, "-k", "result"],
            Some("The new agent finished the Task."),
        )
        .await?;
        lead.invoke(&["task", "close", &task], None).await?;

        let Some(previous) = &previous else {
            return Ok(());
        };
        // The earlier conversation returns without its seat.
        let mut returned = receiver.resume(&world, "returned", None, previous).await?;
        ready_target(&world, &mut returned).await?;
        assert_unseated(&mut returned).await?;
        let body = "Message sent after the earlier conversation returned.";
        let message = send(&mut lead, &team.id, &team.reviewer_id, body).await?;
        observe_waiting(&mut lead, &next, &team, &message, body).await?;
        assert!(!returned.has_input_line(body)?);
        returned.stop().await
    }
    .await;
    if let Err(error) = &followed {
        eprintln!("After opening another agent: {error}");
    }
    let next = match previous {
        Some(previous) if followed.is_ok() => {
            return_in_place(&world, (&mut lead, receiver), next, &team, &previous).await?
        }
        _ => next,
    };
    let team_check = verify(world, [lead, next, verifier], team).await;
    followed.and(team_check)
}

/// Resume the earlier conversation in the window where another agent took its seat.
async fn return_in_place(
    world: &World,
    (lead, receiver): (&mut Member, &Provider),
    mut next: Member,
    team: &SeatedTeam,
    previous: &str,
) -> Result<Member> {
    let target = ready_target(world, &mut next).await?;
    let terminal = next.end_agent().await?;
    wait_for_departure(lead, world.deadline.at(), &target).await?;
    let mut back = receiver
        .resume(world, "back", Some(terminal), previous)
        .await?;
    ready_target(world, &mut back).await?;
    let body = "Message sent after the earlier conversation came back in its window.";
    let message = send(lead, &team.id, &team.reviewer_id, body).await?;
    observe_waiting(lead, &back, team, &message, body).await?;
    Ok(back)
}

async fn working_team(
    binary: &Path,
    peer: &Path,
    sender: &Provider,
    receiver: &Provider,
    hold_before_exit: bool,
) -> Result<(
    World,
    [Member; counts::TEAM_WINDOWS],
    SeatedTeam,
    Option<Box<dyn HeldTurn>>,
)> {
    let mut world = match crate::world::AgentMode::selected()? {
        crate::world::AgentMode::Substitute => World::start(binary, peer).await?,
        crate::world::AgentMode::Real => World::start_real(binary, peer).await?,
    };
    world.start_worker().await?;
    let lead = sender.start(&world, "lead").await?;
    let (subject, held) = if hold_before_exit && receiver.holds_socket_input(world.agents()) {
        let (subject, held) = receiver
            .start_with_held_input(&world, "original", HELD_BEFORE_EXIT)
            .await?;
        (subject, Some(held))
    } else {
        (receiver.start(&world, "original").await?, None)
    };
    let mut windows = [lead, subject, receiver.start(&world, "verifier").await?];
    let team = SeatedTeam::create(&world, &mut windows, "reopening").await?;
    Ok((world, windows, team, held))
}

async fn observe_waiting(
    lead: &mut Member,
    subject: &Member,
    team: &SeatedTeam,
    message: &str,
    body: &str,
) -> Result<()> {
    subject.await_input_line(body).await?;
    confirm_delivery(lead, &team.id, &team.reviewer_id, message).await
}

async fn verify(
    world: World,
    mut windows: [Member; counts::TEAM_WINDOWS],
    team: SeatedTeam,
) -> Result<()> {
    let checked = team.check_alive(&mut windows, &[], &[], &[], &[]).await;
    for window in windows {
        window.stop().await?;
    }
    let stopped = world.finish().await;
    checked.and(stopped)
}

/// Start other agents inside the seated Codex window and run their commands.
pub(crate) async fn reject_nested_agent(
    binary: &Path,
    peer: &Path,
    sender: &Provider,
    receiver: &Provider,
) -> Result<()> {
    let (world, [mut lead, mut reviewer, verifier], team, _) =
        working_team(binary, peer, sender, receiver, false).await?;
    let task = crate::scenarios::task::create::issue(
        &mut lead,
        &format!("id={}", team.reviewer_id),
        "Work that only the seated conversation may report.",
    )
    .await?;
    let other = uuid::Uuid::new_v4().to_string();
    let report = |body: &str, through: &str, env: serde_json::Value| {
        serde_json::json!({
            "args": ["task", "write", task, "-k", "progress"],
            "stdin": body, "through": through, "env": env,
        })
    };

    // A child agent has its own thread in the session of the seated conversation.
    let child = reviewer
        .invoke_inside(report(
            "From a child.",
            "codex",
            serde_json::json!({"CODEX_THREAD_ID": other}),
        ))
        .await?;
    assert_eq!(child["status"], 0, "a child agent lost the seat: {child}");
    let unnamed = reviewer
        .invoke_inside(report(
            "From an older Codex.",
            "codex",
            serde_json::json!({"CODEX_SESSION_ID": ""}),
        ))
        .await?;
    assert_eq!(
        unnamed["status"], 0,
        "an unnamed session lost the seat: {unnamed}"
    );

    for (agent, env) in [
        (
            "codex",
            serde_json::json!({"CODEX_THREAD_ID": other, "CODEX_SESSION_ID": other}),
        ),
        (
            "claude",
            serde_json::json!({"CLAUDE_CODE_SESSION_ID": other}),
        ),
    ] {
        let nested = reviewer
            .invoke_inside(report("From another agent.", agent, env))
            .await?;
        assert_ne!(
            nested["status"], 0,
            "another {agent} used the seat: {nested}"
        );
        let refusal = format!("{}{}", nested["stdout"], nested["stderr"]);
        assert!(
            refusal.contains("member_caller_session_mismatch"),
            "{nested}"
        );
    }

    // A side conversation has its own session, which the window has open.
    let side = uuid::Uuid::new_v4().to_string();
    let window = world.root().join("original");
    std::fs::write(
        window.join("side-threads.json"),
        serde_json::to_vec(&[&side])?,
    )?;
    let env = serde_json::json!({"CODEX_THREAD_ID": side, "CODEX_SESSION_ID": side});
    let side = reviewer
        .invoke_inside(report("From a side conversation.", "codex", env))
        .await?;
    assert_eq!(
        side["status"], 0,
        "a side conversation lost the seat: {side}"
    );

    // An empty variable names no conversation.
    let env = serde_json::json!({"CLAUDE_CODE_SESSION_ID": ""});
    let empty = reviewer
        .invoke_inside(report("With an empty variable.", "codex", env))
        .await?;
    assert_eq!(
        empty["status"], 0,
        "an empty variable lost the seat: {empty}"
    );

    // An earlier version opened the window from Claude Code without recording so.
    let (_, socket): (u32, std::path::PathBuf) =
        serde_json::from_slice(&std::fs::read(window.join("provider-socket"))?)?;
    let record = socket.with_file_name("launch.json");
    let mut launch: serde_json::Value = serde_json::from_slice(&std::fs::read(&record)?)?;
    launch
        .as_object_mut()
        .and_then(|launch| launch.remove("without_claude"))
        .ok_or_else(|| io::Error::other("the launch does not rule out Claude Code"))?;
    std::fs::write(&record, serde_json::to_vec(&launch)?)?;
    let env = serde_json::json!({"CLAUDE_CODE_SESSION_ID": other});
    let older = reviewer
        .invoke_inside(report("From an older window.", "codex", env))
        .await?;
    assert_eq!(older["status"], 0, "an older window lost the seat: {older}");
    verify(world, [lead, reviewer, verifier], team).await
}

/// Qualify the live native launch independently of closed-window resumes.
pub(in crate::scenarios) async fn codex_lifecycle(
    binary: &Path,
    peer: &Path,
    provider: &Provider,
) -> Result<()> {
    if provider.name != "Codex" {
        return Err(io::Error::other("Codex lifecycle requires the Codex substitute").into());
    }
    let mut world = World::start(binary, peer).await?;
    world.start_worker().await?;
    let mut lead = provider.start(&world, "lead").await?;
    let (mut reviewer, mut verifier) = tokio::try_join!(
        provider.start(&world, "reviewer"),
        provider.start(&world, "verifier"),
    )?;
    let mut windows = [lead, reviewer, verifier];
    let team = SeatedTeam::create(&world, &mut windows, "codex-lifecycle").await?;
    [lead, reviewer, verifier] = windows;

    let parallel = async {
        let review_body = "Concurrent Codex launch reviewer Message";
        let verify_body = "Concurrent Codex launch verifier Message";
        send(&mut lead, &team.id, &team.reviewer_id, review_body).await?;
        send(&mut lead, &team.id, &team.verifier_id, verify_body).await?;
        reviewer.conversation_shows_once(review_body).await?;
        verifier.conversation_shows_once(verify_body).await?;
        assert!(!reviewer.has_input_line(verify_body)?);
        assert!(!verifier.has_input_line(review_body)?);
        println!("PASS simultaneous Codex launches delivered each Message once");
        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
    }
    .await;

    let unseatable = async {
        use crate::providers::codex::STARTUP_THREADS;
        use tokio::time::{Duration, Instant, sleep_until};
        let (mut empty, mut multiple) = tokio::try_join!(
            provider.start_with(&world, "empty", &[(STARTUP_THREADS, "0")]),
            provider.start_with(&world, "multiple", &[(STARTUP_THREADS, "2")]),
        )?;
        let past_startup = Instant::now() + Duration::from_secs(11);
        sleep_until(past_startup).await;
        let public = lead.invoke(&["pane", "list"], None).await?;
        let rows = target_rows(&public)?;
        let empty_label = format!("Codex ({})", empty.provider_pid()?);
        let multiple_label = format!("Codex ({})", multiple.provider_pid()?);
        assert!(
            !rows
                .iter()
                .any(|row| row["label"] == empty_label || row["label"] == multiple_label)
        );
        let mut closed = Vec::new();
        for (name, member) in [("empty", &mut empty), ("multiple", &mut multiple)] {
            if let Err(error) = member.cli_response(&["member", "show"], None).await {
                closed.push(format!("{name}: TUI ended while awaiting a seat: {error}"));
            }
        }
        if !closed.is_empty() {
            return Err(io::Error::other(closed.join("; ")).into());
        }
        empty.stop().await?;
        multiple.stop().await?;
        println!("PASS zero and multiple conversations kept the TUI open");
        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
    }
    .await;
    if let Err(error) = &unseatable {
        eprintln!("FAIL unseatable Codex: {error}");
    }

    let switched = async {
        let target = own_pane(&mut reviewer, &team.id, &team.reviewer_id).await?;
        let paused = reviewer.pause_delivery()?;
        let old = reviewer.session_id().ok_or("reviewer's Codex session missing")?.to_owned();
        let fresh = uuid::Uuid::new_v4().to_string();
        let path = world.root().join("reviewer/loaded-threads.json");
        let publish = |threads: &[&str]| -> Result<()> {
            let temp = path.with_extension("tmp");
            std::fs::write(&temp, serde_json::to_vec(threads)?)?;
            std::fs::rename(temp, &path)?;
            Ok(())
        };
        publish(&[&old, &fresh])?;
        let old_body = "Message addressed to the previous Codex conversation";
        let task_body = "Task addressed to the previous Codex conversation";
        let pending = send(&mut lead, &team.id, &team.reviewer_id, old_body).await?;
        waiting(&mut lead, &team.id, &team.reviewer_id, &pending).await?;
        let task = crate::scenarios::task::create::issue(
            &mut lead,
            &format!("id={}", team.reviewer_id),
            task_body,
        )
        .await?;
        paused.resume()?;
        wait_for_departure(&mut lead, world.deadline.at(), &target).await?;
        let assert_no_old_input = |reviewer: &Member| -> Result<()> {
            // The dedicated substitute records inputs to every loaded thread.
            assert!(!reviewer.has_input_line(old_body)?);
            assert!(!crate::providers::has_task_input(reviewer, &task, task_body)?);
            Ok(())
        };
        let overlap_control = "Verifier receives Messages while old and new Codex conversations overlap";
        send(&mut lead, &team.id, &team.verifier_id, overlap_control).await?;
        verifier.conversation_shows_once(overlap_control).await?;
        assert_no_old_input(&reviewer)?;

        publish(&[&fresh])?;
        let label = format!("Codex ({})", reviewer.provider_pid()?);
        lead.await_target_labels(&[&label]).await?;
        let inventory = lead.invoke(&["pane", "list"], None).await?;
        assert!(
            target_rows(&inventory)?
                .iter()
                .any(|row| row["label"] == label && row["target_id"] == target),
            "{inventory}"
        );
        assert_unseated(&mut reviewer).await?;
        let current = "Verifier still receives Messages after the conversation change";
        send(&mut lead, &team.id, &team.verifier_id, current).await?;
        verifier.conversation_shows_once(current).await?;
        let row = message_receipt(&mut lead, &team.id, &team.reviewer_id, &pending).await?;
        assert_ne!(row["delivery_stage"], "started", "{row}");
        assert_no_old_input(&reviewer)?;
        println!(
            "PASS old Message and Task entered neither Codex conversation during or after the overlap"
        );
        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
    }
    .await;
    if let Err(error) = &switched {
        eprintln!("FAIL changed Codex conversation: {error}");
    }
    let finish = world.finish().await;
    parallel.and(unseatable).and(switched).and(finish)
}
