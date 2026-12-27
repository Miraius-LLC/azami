//! Run the shared Message scenes in isolated Herdr panes.

use std::path::Path;

use azami_e2e::{Result, World, scenarios::message};

use crate::real::Session;

pub(super) mod write;

pub(super) async fn run(binary: &Path, peer: &Path, herdr: &Path, action: &str) -> Result<()> {
    let mode = azami_e2e::world::AgentMode::selected()?;
    let native = if action == "message/write" && mode == azami_e2e::world::AgentMode::Substitute {
        let result = write::native_input(binary, peer, herdr).await;
        if let Err(error) = &result {
            eprintln!("Herdr native input: {error}");
        }
        result
    } else {
        Ok(())
    };
    let world = match mode {
        azami_e2e::world::AgentMode::Substitute => World::start(binary, peer).await?,
        azami_e2e::world::AgentMode::Real => World::start_real(binary, peer).await?,
    };
    let (mut world, host) = Session::attach(herdr, world).await?;
    let outcome = match (
        action,
        mode,
        std::env::var("AZAMI_E2E_REAL_DELIVERY").as_deref(),
    ) {
        ("message/write", azami_e2e::world::AgentMode::Real, Ok(event)) => {
            write::real_delivery(&mut world, &host, event).await
        }
        _ => message::run(action, &mut world).await,
    };
    let finish = Session::finish(host, world).await;
    outcome.and(finish).and(native)
}
