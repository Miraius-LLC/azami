//! Internal execution of the registered plugin callbacks.

use std::collections::BTreeMap;

pub use azami_plugin::ServerStarted;
use azami_plugin::{HookRegistry, Plugin, Priority, ServerStartedCallback};

type Action<E> = Box<dyn Fn(&E) + Send + Sync>;

/// Callbacks for one hook point that carries events of type `E`.
pub struct ActionHook<E> {
    callbacks: BTreeMap<Priority, Vec<Action<E>>>,
}

impl<E> Default for ActionHook<E> {
    fn default() -> Self {
        Self {
            callbacks: BTreeMap::new(),
        }
    }
}

impl<E> ActionHook<E> {
    pub fn add(&mut self, priority: Priority, callback: Action<E>) {
        self.callbacks.entry(priority).or_default().push(callback);
    }

    pub fn run(&self, event: &E) {
        for callback in self.callbacks.values().flatten() {
            callback(event);
        }
    }
}

/// Registered callbacks for the supported hook points.
#[derive(Default)]
pub struct Hooks {
    pub server_started: ActionHook<ServerStarted>,
}

impl HookRegistry for Hooks {
    fn on_server_started(&mut self, priority: Priority, callback: ServerStartedCallback) {
        self.server_started.add(priority, callback);
    }
}

impl Hooks {
    /// Register every plugin in order.
    pub fn with_plugins(plugins: &[&dyn Plugin]) -> Self {
        let mut hooks = Self::default();
        for plugin in plugins {
            plugin.register(&mut hooks);
        }
        hooks
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use azami_plugin::DEFAULT_PRIORITY;
    use std::sync::{Arc, Mutex};

    #[test]
    fn actions_run_in_priority_then_registration_order() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let mut hook = ActionHook::<u8>::default();
        for (priority, label) in [
            (20, "late"),
            (DEFAULT_PRIORITY, "first"),
            (DEFAULT_PRIORITY, "second"),
        ] {
            let seen = Arc::clone(&seen);
            hook.add(
                priority,
                Box::new(move |_| seen.lock().unwrap().push(label)),
            );
        }
        hook.run(&0);
        assert_eq!(*seen.lock().unwrap(), ["first", "second", "late"]);
    }

    #[test]
    fn runs_a_startup_callback_registered_through_the_plugin_contract() {
        struct StartupPlugin(Arc<Mutex<Vec<String>>>);

        impl Plugin for StartupPlugin {
            fn name(&self) -> &'static str {
                "startup-test"
            }

            fn register(&self, hooks: &mut dyn HookRegistry) {
                let seen = Arc::clone(&self.0);
                hooks.on_server_started(
                    DEFAULT_PRIORITY,
                    Box::new(move |event| seen.lock().unwrap().push(event.listen.clone())),
                );
            }
        }

        let seen = Arc::new(Mutex::new(Vec::new()));
        let hooks = Hooks::with_plugins(&[&StartupPlugin(Arc::clone(&seen))]);
        assert!(seen.lock().unwrap().is_empty());
        hooks.server_started.run(&ServerStarted {
            listen: "127.0.0.1:7420".into(),
        });
        assert_eq!(*seen.lock().unwrap(), ["127.0.0.1:7420"]);
    }
}
