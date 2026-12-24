//! Run the shared Message scenes in isolated Herdr panes.

use std::path::Path;

use azami_e2e::{Result, World, scenarios::message};

use crate::real::Session;

pub(super) async fn run(binary: &Path, peer: &Path, herdr: &Path, action: &str) -> Result<()> {
    let (mut world, host) = Session::attach(herdr, World::start(binary, peer).await?).await?;
    let outcome = message::run(action, &mut world).await;
    let finish = Session::finish(host, world).await;
    outcome.and(finish)
}
