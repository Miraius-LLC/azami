//! Keep working Teams through an Azami Server restart or a Herdr restart.

use std::path::Path;

use azami_e2e::{Result, World, counts::RESTART_ROUNDS, providers::Provider, world::AgentMode};

use crate::{formation::TeamPanes, real::Session};

pub(super) async fn run(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    providers: &[&Provider],
) -> Result<()> {
    let server = restart(binary, peer, herdr, providers, false).await;
    if let Err(error) = &server {
        eprintln!("Server restart: {error}");
    }
    if AgentMode::selected()? == AgentMode::Real {
        println!(
            "SKIP Herdr restart: restoring a conversation in a restarted host needs a substitute session"
        );
        return server;
    }
    let host = restart(binary, peer, herdr, providers, true).await;
    server.and(host)
}

async fn restart(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    providers: &[&Provider],
    restart_host: bool,
) -> Result<()> {
    for (index, first) in providers.iter().enumerate() {
        for second in &providers[index + 1..] {
            let mut world = match AgentMode::selected()? {
                AgentMode::Substitute => World::start(binary, peer).await?,
                AgentMode::Real => World::start_real(binary, peer).await?,
            };
            let mut host = Session::start(herdr, world.root(), world.deadline).await?;
            host.enable_worker(&world)?;
            world.start_worker().await?;
            let mut main = TeamPanes::start(&world, &host, "main", first, second).await?;
            let mut neighbor = TeamPanes::start(&world, &host, "neighbor", second, first).await?;
            main.await_windows().await?;
            neighbor.await_windows().await?;
            let team = main.form("main").await?;
            let other = neighbor.form("neighbor").await?;

            for round in 1..=RESTART_ROUNDS {
                if restart_host {
                    host = host.restart().await?;
                    let inventory = host.invoke(&["pane", "list"]).await?;
                    println!("Herdr restart {round}: {inventory}");
                    main = main
                        .resume(&world, &host, &inventory, [first, second, first], round)
                        .await?;
                    neighbor = neighbor
                        .resume(&world, &host, &inventory, [second, first, second], round)
                        .await?;
                } else {
                    world.restart_server().await?;
                    println!("Server restart {round}");
                }
                main.await_windows().await?;
                neighbor.await_windows().await?;
                main.check(&team, &neighbor, Some(&other), &[], &[]).await?;
            }
            neighbor.check(&other, &main, Some(&team), &[], &[]).await?;
            host.stop().await?;
            world.finish().await?;
        }
    }
    Ok(())
}
