//! Herdr integration for Formation. It associates Members with the agent
//! sessions in Herdr panes.

/// Stop a hung test. A correct run finishes long before this. The limit stays below the
/// product's 30-second sweep, which could otherwise stand in for a lost signal.
#[cfg(all(test, unix))]
const HANG_GUARD: std::time::Duration = std::time::Duration::from_secs(20);

#[cfg(unix)]
mod connection;
#[cfg(unix)]
mod observation;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod picker;
#[cfg(unix)]
pub mod service;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod setup;
#[cfg(windows)]
pub mod windows_foreground;
#[cfg(unix)]
mod worker;

#[cfg(unix)]
pub use observation::{claude_binding, parse_claude_binding, parse_codex_binding};

#[cfg(unix)]
pub use worker::{HerdrSocketError, HerdrWorkerHost, HerdrWorkerProvider, herdr_socket_path};

/// Read the target of a hook launched from a Herdr pane.
#[cfg(unix)]
pub fn hook_target() -> Option<String> {
    std::env::var("HERDR_PANE_ID")
        .ok()
        .filter(|id| !id.is_empty())
}

use azami_plugin::{HookRegistry, Plugin, SkillBundle};

const SKILLS: [SkillBundle; 1] = [SkillBundle {
    name: "azami-herdr",
    markdown: include_str!("../skills/azami-herdr/SKILL.md"),
    policy: include_str!("../skills/azami-herdr/agents/openai.yaml"),
}];

pub struct HerdrPlugin;

impl Plugin for HerdrPlugin {
    fn name(&self) -> &'static str {
        "herdr"
    }

    fn skills(&self) -> &'static [SkillBundle] {
        &SKILLS
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn setup(
        &self,
        selection: azami_plugin::setup::Selection,
    ) -> azami_plugin::HostFuture<'_, Option<azami_plugin::setup::Offer>> {
        Box::pin(std::future::ready(setup::discover(selection)))
    }

    #[cfg(windows)]
    fn setup(
        &self,
        selection: azami_plugin::setup::Selection,
    ) -> azami_plugin::HostFuture<'_, Option<azami_plugin::setup::Offer>> {
        use azami_plugin::setup::{Offer, Selection};

        // Windows installs only the Worker integration. The Herdr popup
        // manifest is packaged for Unix.
        Box::pin(std::future::ready(
            matches!(selection, Selection::Explicit).then(|| Offer {
                label: "Herdr",
                guide: concat!(
                    env!("CARGO_PKG_REPOSITORY"),
                    "/blob/develop/plugins/herdr/skills/azami-herdr/SKILL.md"
                ),
                selected: true,
                registration: Box::new(WindowsRegistration),
            }),
        ))
    }

    fn register(&self, _: &mut dyn HookRegistry) {}
}

#[cfg(windows)]
struct WindowsRegistration;

#[cfg(windows)]
impl azami_plugin::setup::Registration for WindowsRegistration {
    fn apply(
        &self,
        _: azami_plugin::setup::Action,
        _: bool,
    ) -> azami_plugin::HostFuture<
        '_,
        Result<azami_plugin::setup::Applied, azami_plugin::setup::Failure>,
    > {
        Box::pin(std::future::ready(Ok(
            azami_plugin::setup::Applied::Managed,
        )))
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use worker::{codex_launch_directory_at, current_unix_pane};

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declares_a_plugin_owned_skill() {
        let [skill] = HerdrPlugin.skills() else {
            panic!("expected one skill contribution");
        };
        assert_eq!(skill.name, "azami-herdr");
        assert!(
            skill
                .markdown
                .lines()
                .any(|line| line == "name: azami-herdr")
        );
        assert!(skill.markdown.contains("disable-model-invocation: true"));
        assert!(skill.policy.contains("allow_implicit_invocation: false"));
    }
}

#[cfg(all(windows, test))]
#[tokio::test]
async fn windows_setup_keeps_herdr_registration_explicit() {
    use azami_plugin::setup::{Action, Applied, Selection};

    for enabled in [None, Some(false), Some(true)] {
        assert!(
            HerdrPlugin
                .setup(Selection::Automatic { enabled })
                .await
                .is_none()
        );
    }

    let offer = HerdrPlugin.setup(Selection::Explicit).await.unwrap();
    assert!(offer.selected);
    assert!(matches!(
        offer
            .registration
            .apply(Action::Enable, true)
            .await
            .unwrap(),
        Applied::Managed
    ));
}
