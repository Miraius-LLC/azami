use std::path::Path;

use crate::world::{departure::*, formation::SeatedTeam};
use crate::{Result, providers::Provider};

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
    let outcome = waiting(&mut a, &team, &original, &pending).await;
    let active = SeatedTeam {
        id: team,
        reviewer_id: replacement,
        verifier_id: verifier,
    };
    let team_check = neighbor.verify(world, [a, next, c], active, &[]).await;
    outcome.and(team_check)
}
