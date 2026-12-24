//! Reject an occupied Role while its current Member has a waiting Message.

use std::path::Path;

use crate::{
    Result,
    providers::Provider,
    world::{
        departure::{Fixture, PENDING, assert_unseated, confirm_delivery, ready_target},
        formation::SeatedTeam,
    },
};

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
        pending,
        paused,
        ..
    } = Fixture::start(binary, peer, sender, receiver).await?;

    let mut candidate = receiver.start(&world, "candidate").await?;
    let target = ready_target(&world, &mut candidate).await?;
    let entry = format!("reviewer@{target}");
    a.expect_failure(
        &["member", "add", "--team", &team, &entry],
        "member_add_role_unavailable",
    )
    .await?;
    assert_unseated(&mut candidate).await?;

    paused.resume()?;
    b.conversation_shows_once(PENDING).await?;
    confirm_delivery(&mut a, &team, &original, &pending).await?;
    assert!(!candidate.has_input_line(PENDING)?);
    candidate.stop().await?;

    let active = SeatedTeam {
        id: team,
        reviewer_id: original,
        verifier_id: verifier,
    };
    neighbor.verify(world, [a, b, c], active, &[]).await
}
