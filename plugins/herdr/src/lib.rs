//! Herdr integration for Formation. It associates Members with the agent
//! sessions in Herdr panes.

#[cfg(unix)]
mod observation;
#[cfg(unix)]
mod worker;

#[cfg(unix)]
pub use worker::HerdrWorkerProvider;

use azami_plugin::{DEFAULT_PRIORITY, HookRegistry, Plugin};

pub struct HerdrPlugin;

impl Plugin for HerdrPlugin {
    fn name(&self) -> &'static str {
        "herdr"
    }

    fn register(&self, hooks: &mut dyn HookRegistry) {
        hooks.on_server_started(
            DEFAULT_PRIORITY,
            Box::new(|event| {
                tracing::info!(listen = %event.listen, "Herdr integration started");
            }),
        );
    }
}
