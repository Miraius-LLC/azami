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
        neighbor,
        team,
        pane,
        paused,
        ..
    } = Fixture::start(binary, peer, sender, receiver).await?;
    a.invoke(&["team", "close", "departing"], None).await?;
    let history = a.invoke(&["team", "show", &team], None).await?;
    let status = &history["result"]["contexts"][0]["result"];
    assert_eq!(status["team_id"], team, "{history}");
    assert_eq!(status["ended"], true, "{history}");
    assert_unseated(&mut a).await?;
    assert_unseated(&mut b).await?;
    paused.resume()?;

    let closed = "Team departing has closed.";
    a.conversation_shows_once(closed).await?;
    b.conversation_shows_once(closed).await?;
    c.conversation_shows_once(closed).await?;
    let mut windows = [a, b, c];
    let next = SeatedTeam::create(&world, &mut windows, "next-team").await?;
    let [lead, reviewer, verifier] = &mut windows;
    assert_eq!(own_pane(reviewer, &next.id, &next.reviewer_id).await?, pane);
    assert_ne!(next.id, team, "rebuilding reused the closed Team");
    for old_window in [lead, reviewer, verifier] {
        assert!(!old_window.has_input_line(PENDING)?);
        assert!(old_window.check_input_count(closed)?);
    }
    neighbor.verify(world, windows, next, &[team]).await
}
