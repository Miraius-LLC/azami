//! Keep the same seated Herdr conversations after replacing the Worker.

use std::path::Path;

use azami_e2e::{Result, World, counts::RESTART_ROUNDS, providers::Provider, world::AgentMode};

use crate::{formation::TeamPanes, real::Session};

pub(super) async fn run(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    providers: &[&Provider],
) -> Result<()> {
    for (index, first) in providers.iter().enumerate() {
        for second in &providers[index + 1..] {
            let mut world = match AgentMode::selected()? {
                AgentMode::Substitute => World::start(binary, peer).await?,
                AgentMode::Real => World::start_real(binary, peer).await?,
            };
            let host = Session::start(herdr, world.root(), world.deadline).await?;
            host.enable_worker(&world)?;
            world.start_worker().await?;
            let mut main = TeamPanes::start(&world, &host, "main", first, second).await?;
            let mut neighbor = TeamPanes::start(&world, &host, "neighbor", second, first).await?;
            main.await_windows().await?;
            neighbor.await_windows().await?;
            let team = main.form("main").await?;
            let other = neighbor.form("neighbor").await?;

            for round in 1..=RESTART_ROUNDS {
                world.restart_worker(world.cli()?).await?;
                main.await_windows().await?;
                neighbor.await_windows().await?;
                println!("Worker restart {round}");
                main.check(&team, &neighbor, Some(&other), &[], &[]).await?;
            }
            neighbor.check(&other, &main, Some(&team), &[], &[]).await?;
            host.stop().await?;
            world.finish().await?;
        }
    }
    Ok(())
}
