//! Run the shared Task scenes in isolated Herdr panes.

use std::path::Path;

use azami_e2e::{Result, World, providers::Provider, scenarios::task};

use crate::real::Session;

pub(super) async fn run(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    action: &str,
    providers: &[&Provider],
) -> Result<()> {
    for (index, lead) in providers.iter().enumerate() {
        for reviewer in &providers[index + 1..] {
            let (mut world, host) =
                Session::attach(herdr, World::start(binary, peer).await?).await?;
            let outcome = async {
                world.start_worker().await?;
                let mut coordinator = lead.start(&world, "lead").await?;
                let mut member = reviewer.start(&world, "reviewer").await?;
                coordinator.await_targets(2).await?;
                task::run(action, &world, lead, &mut coordinator, &mut member).await
            }
            .await;
            let finish = Session::finish(host, world).await;
            outcome.and(finish)?;
        }
    }
    Ok(())
}
