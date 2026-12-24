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
        mut b,
        c,
        verifier,
        neighbor,
        team,
        original,
        pane,
        pending,
        paused,
        ..
    } = Fixture::start(binary, peer, sender, receiver).await?;
    a.invoke(&["member", "delete", &original, "--team", &team], None)
        .await?;
    let membership = team_status(&mut a, &team).await?;
    assert!(!has_member(&membership, &original), "{membership}");
    assert_unseated(&mut b).await?;
    paused.resume()?;
    let destination = ready_target(&world, &mut b).await?;
    let replacement = replace_member(&mut a, &team, &destination).await?;
    assert_ne!(replacement, original);
    assert_eq!(own_pane(&mut b, &team, &replacement).await?, pane);
    deliver_new(&mut a, &b, &team, &replacement).await?;
    assert!(!b.has_input_line(PENDING)?);
    let outcome = waiting(&mut a, &team, &original, &pending).await;
    let active = SeatedTeam {
        id: team,
        reviewer_id: replacement,
        verifier_id: verifier,
    };
    let team_check = neighbor.verify(world, [a, b, c], active, &[]).await;
    outcome.and(team_check)
}
