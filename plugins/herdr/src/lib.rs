//! Herdr integration for Formation. It associates Members with the agent
//! sessions in Herdr panes.

#[cfg(unix)]
mod observation;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod owned;
#[cfg(windows)]
pub mod windows_owned;
#[cfg(unix)]
mod worker;

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use owned::OwnedLaunchVerifier;
#[cfg(unix)]
pub use worker::{HerdrSocketError, HerdrWorkerHost, HerdrWorkerProvider, herdr_socket_path};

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

#[cfg(all(test, unix))]
fn report_latency(name: &str, mut samples: Vec<u128>) {
    samples.sort_unstable();
    let quantile = |percent: usize| samples[(samples.len() * percent).div_ceil(100) - 1];
    println!(
        "{name}: n={} p50={:.3} us p95={:.3} us p99={:.3} us",
        samples.len(),
        quantile(50) as f64 / 1_000.0,
        quantile(95) as f64 / 1_000.0,
        quantile(99) as f64 / 1_000.0,
    );
}
