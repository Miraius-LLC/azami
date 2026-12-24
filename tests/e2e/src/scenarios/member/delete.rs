use std::path::Path;

use crate::world::{departure::*, formation::SeatedTeam};
use crate::{Result, providers::Provider, trace::Signal};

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
    assert_unseated(&mut b).await?;
    paused.resume()?;
    let destination = match label {
        Some(label) => {
            a.await_target_labels(&[label]).await?;
            label.to_owned()
        }
        None => ready_target(&world, &mut b).await?,
    };
    let replacement = replace_member(&mut a, &team, &destination).await?;
    assert_ne!(replacement, original);
    assert_eq!(own_pane(&mut b, &team, &replacement).await?, pane);
    deliver_new(&mut a, &b, &team, &replacement).await?;
    assert!(!b.has_input_line(PENDING)?);
    let delivery = Signal::begin("undelivered Message after Member deletion");
    let outcome = async {
        let row = message_receipt(&mut a, &team, &original, &pending)
            .await
            .inspect_err(|_| delivery.missing())?;
        match row["delivery_stage"].as_str() {
            Some("waiting") => delivery.seen("no input and sender list is waiting"),
            Some("unknown") => delivery.product_failed("no input and sender list is unknown"),
            _ => delivery.missing(),
        }
        assert_waiting(&row)
    }
    .await;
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
