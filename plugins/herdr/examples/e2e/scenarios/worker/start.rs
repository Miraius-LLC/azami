//! Open an isolated Herdr pane before starting the Worker.

use std::path::Path;

use azami_e2e::{Result, World, providers::Provider, scenarios::worker::start};

use crate::real::Session;

pub(super) async fn run(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    coordinator: &Provider,
    receiver: &Provider,
) -> Result<()> {
    let (mut world, host) = Session::attach(herdr, World::start(binary, peer).await?).await?;
    let outcome = start::after_window(&mut world, coordinator, receiver).await;
    let finish = Session::finish(host, world).await;
    outcome.and(finish)
}
