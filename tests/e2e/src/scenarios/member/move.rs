use std::path::Path;

use crate::world::{departure::*, formation::SeatedTeam};
use crate::{Result, providers::Provider};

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
    wait_for_departure(&mut a, world.deadline, &pane).await?;
    let pending_before_move = waiting(&mut a, &team, &original, &pending).await;

    let mut next = receiver.start(&world, "next").await?;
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
