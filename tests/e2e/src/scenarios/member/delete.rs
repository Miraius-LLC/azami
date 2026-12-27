use std::path::Path;

use crate::world::{departure::*, formation::SeatedTeam};
use crate::{Result, providers::Provider};

pub(crate) async fn run(
    binary: &Path,
    peer: &Path,
    sender: &Provider,
    receiver: &Provider,
) -> Result<()> {
    let fixture = Fixture::start(binary, peer, sender, receiver).await?;
    delete_from_fixture(fixture, None, async || Ok(())).await
}

/// Exercise the same departure against an already seated terminal fixture.
pub async fn delete_from_fixture(
    fixture: Fixture,
    label: Option<&str>,
    shutdown: impl AsyncFnOnce() -> Result<()>,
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
    } = fixture;
    a.invoke(&["member", "delete", &original, "--team", &team], None)
        .await?;
    let membership = team_status(&mut a, &team).await?;
    assert!(!has_member(&membership, &original), "{membership}");
    // The same endpoint also identifies the window for member show.
    paused.resume()?;
    a.await_seating_target(&pane).await?;
    assert_unseated(&mut b).await?;
    let destination = match label {
        Some(label) => {
            a.await_target_labels(&[label]).await?;
            label.to_owned()
        }
        None => {
            // The coordinator still has authority to find the former Member's window.
            a.await_target_id(&pane).await?;
            pane.clone()
        }
    };
    let replacement = replace_member(&mut a, &team, &destination).await?;
    assert_ne!(replacement, original);
    assert_eq!(own_pane(&mut b, &team, &replacement).await?, pane);
    deliver_new(&mut a, &b, &team, &replacement).await?;
    assert!(!b.has_input_line(PENDING)?);
    let outcome = not_delivered(&mut a, &team, &original, &pending).await;
    let active = SeatedTeam {
        id: team,
        reviewer_id: replacement,
        verifier_id: verifier,
    };
    let team_check = neighbor
        .verify_before_shutdown(world, [a, b, c], active, &[], shutdown)
        .await;
    outcome.and(team_check)
}
