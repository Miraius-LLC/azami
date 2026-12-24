use std::{io, path::Path};

use crate::world::{departure::*, formation::SeatedTeam};
use crate::{Member, Result, World, counts, providers::Provider};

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
    confirm_delivery(coordinator, team, member, message).await
}

pub(crate) async fn close_window(
    binary: &Path,
    peer: &Path,
    sender: &Provider,
    receiver: &Provider,
) -> Result<()> {
    lose_conversation(binary, peer, sender, receiver, false).await
}

pub(crate) async fn end_agent(
    binary: &Path,
    peer: &Path,
    sender: &Provider,
    receiver: &Provider,
) -> Result<()> {
    lose_conversation(binary, peer, sender, receiver, true).await
}

async fn lose_conversation(
    binary: &Path,
    peer: &Path,
    sender: &Provider,
    receiver: &Provider,
    keep_window: bool,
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
    let terminal = if keep_window {
        Some(b.end_agent().await?)
    } else {
        b.close_terminal().await?;
        None
    };
    wait_for_departure(&mut a, world.deadline, &pane).await?;

    let mut next = if let Some(terminal) = terminal {
        receiver.reopen(&world, "next", terminal).await?
    } else {
        receiver.start(&world, "next").await?
    };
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
    resume(binary, peer, sender, receiver, true).await
}

pub(crate) async fn resume_in_new_window(
    binary: &Path,
    peer: &Path,
    sender: &Provider,
    receiver: &Provider,
) -> Result<()> {
    resume(binary, peer, sender, receiver, false).await
}

async fn resume(
    binary: &Path,
    peer: &Path,
    sender: &Provider,
    receiver: &Provider,
    same_window: bool,
) -> Result<()> {
    let (world, [mut lead, mut subject, verifier], team) =
        working_team(binary, peer, sender, receiver).await?;
    let session = subject
        .session_id()
        .ok_or_else(|| io::Error::other("the original conversation has no saved ID"))?
        .to_owned();
    let mut target = own_pane(&mut subject, &team.id, &team.reviewer_id).await?;
    let mut delivery = Ok(());
    for round in 1..=counts::RESTART_ROUNDS {
        let terminal = subject.end_agent().await?;
        let terminal = if same_window {
            Some(terminal)
        } else {
            drop(terminal);
            None
        };
        wait_for_departure(&mut lead, world.deadline, &target).await?;
        let body = format!("Message {round} sent while the saved conversation was offline.");
        let message = send(&mut lead, &team.id, &team.reviewer_id, &body).await?;
        subject = receiver
            .resume(&world, &format!("resumed-{round}"), terminal, &session)
            .await?;
        let resumed_target = ready_target(&world, &mut subject).await?;
        if (resumed_target == target) != same_window {
            return Err(io::Error::other(format!(
                "Unexpected target after reopening: {target} -> {resumed_target}"
            ))
            .into());
        }
        target = resumed_target;
        println!("OBSERVED reopening {round}: saved conversation is public at {target}");
        delivery = observe_waiting(&mut lead, &subject, &team, &message, &body).await;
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
    let (world, [mut lead, mut subject, verifier], team) =
        working_team(binary, peer, sender, receiver).await?;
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

async fn working_team(
    binary: &Path,
    peer: &Path,
    sender: &Provider,
    receiver: &Provider,
) -> Result<(World, [Member; counts::TEAM_WINDOWS], SeatedTeam)> {
    let mut world = match crate::world::AgentMode::selected()? {
        crate::world::AgentMode::Substitute => World::start(binary, peer).await?,
        crate::world::AgentMode::Real => World::start_real(binary, peer).await?,
    };
    world.start_worker().await?;
    let mut windows = [
        sender.start(&world, "lead").await?,
        receiver.start(&world, "original").await?,
        receiver.start(&world, "verifier").await?,
    ];
    let team = SeatedTeam::create(&world, &mut windows, "reopening").await?;
    Ok((world, windows, team))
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
