//! Reuse the CLI departure scenario with seats in isolated Herdr panes.

use std::path::Path;

use azami_e2e::{
    Result, World,
    providers::Provider,
    scenarios::delete_from_fixture,
    world::{
        departure::{Fixture, Neighbor},
        formation::SeatedTeam,
    },
};

use crate::{
    formation::{FormedTeam, TeamPanes},
    real::Session,
};

pub(super) async fn run(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    providers: &[&Provider],
) -> Result<()> {
    for (index, first) in providers.iter().enumerate() {
        for second in &providers[index + 1..] {
            let mut world = World::start(binary, peer).await?;
            let host = Session::start(herdr, world.root(), world.deadline).await?;
            host.enable_worker(&world)?;
            world.start_worker().await?;
            let mut main = TeamPanes::start(&world, &host, "departing", first, second).await?;
            let mut neighbor = TeamPanes::start(&world, &host, "neighbor", second, first).await?;
            main.await_windows().await?;
            neighbor.await_windows().await?;
            let roles = ["reviewer", "verifier"];
            let team = seated(main.form_as("departing", roles).await?);
            let other = seated(neighbor.form_as("neighbor", roles).await?);
            let label = main.members[0].label.clone();
            let neighbor = Neighbor::seated(other, neighbor.into_members());
            let case = Fixture::from_seated(world, main.into_members(), team, neighbor).await?;
            delete_from_fixture(case, Some(&label), async || Ok(host.stop().await?)).await?;
        }
    }
    Ok(())
}

fn seated(team: FormedTeam) -> SeatedTeam {
    let [reviewer_id, verifier_id] = team.members;
    SeatedTeam {
        id: team.id,
        reviewer_id,
        verifier_id,
    }
}
