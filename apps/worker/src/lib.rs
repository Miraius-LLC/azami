//! Node Worker application surface for azami.

/// Stop a hung test. A correct run finishes long before this. The limit stays below the
/// product's 30-second sweep, which could otherwise stand in for a lost signal.
#[cfg(test)]
const HANG_GUARD: std::time::Duration = std::time::Duration::from_secs(20);

mod catalog;
#[path = "claude/qualified/session_start.rs"]
mod claude_session_start;
pub use claude_session_start::matches_claude_session;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod claude;
mod connection;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod continuation;
mod delivery;
pub mod diagnostics;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod foreground;
mod host;
pub mod managed_connection;
mod member_credentials;
mod observations;
#[cfg(unix)]
pub mod receipt_host;
#[cfg(unix)]
pub mod reconnect;
#[cfg(unix)]
pub mod target_resolution;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod window_records;

pub use catalog::product_catalog;
#[cfg(windows)]
pub use connection::run_foreground_worker;
pub use connection::{
    WorkerLifecycle, run_connection_with_host, run_connection_with_input_gate,
    run_connection_with_input_gate_and_receipts, run_connection_with_worker_and_receipts,
    run_connection_with_worker_and_receipts_observed, run_managed_connection,
    transient_worker_connection_failure,
};
#[cfg(windows)]
pub use delivery::launched_codex;
pub use delivery::{
    DeferralReason, DeliveryDisposition, DeliveryInputGate, NativeDelivery, OfferDeferralReason,
    codex_steer_refusal, defer_unroutable_offer, route_delivery, select_native_route,
};
#[cfg(unix)]
pub use delivery::{hook_receipts, native_input};
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use foreground::{antigravity, foreground_conversation};
pub use host::{ActiveHost, ObservationPayload, ObservationReports, start_host};
pub use member_credentials::{
    MemberCredentialExchangeError, discover_member_seats, exchange_member_credential,
    request_member_credential,
};
pub use observations::{WorkerObservations, check_local_member_binding, verify_local_binding};

/// Shared server failure classification for this surface.
pub use azami_client::ClientError as ServerFailure;

use azami_config::ResolvedSettings;
use azami_plugin::{HostUnavailable, ProviderSettings, WorkerHost, WorkerProvider};

/// Activate a provider with the Worker's resolved deadline and local socket.
///
/// A disabled provider is represented by `None` and receives no settings.
pub fn activate_provider(
    enabled: Option<&dyn WorkerProvider>,
    settings: &ResolvedSettings<'_>,
) -> Result<Option<Box<dyn WorkerHost>>, HostUnavailable> {
    enabled
        .map(|provider| {
            let mut provider_settings = ProviderSettings::new(settings.delivery_deadline_ms.value);
            if let Some(socket) = &settings.worker_provider_socket {
                provider_settings = provider_settings.with_socket_path(socket.value.clone());
            }
            provider.activate(provider_settings)
        })
        .transpose()
}

// Synthetic Unix PIDs must not resolve to real processes in parallel tests.
#[cfg(all(test, unix))]
const SYNTHETIC_PID: u32 = i32::MAX as u32 + 1;

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
mod test_terminal;

#[cfg(test)]
mod tests {
    use super::*;
    use azami_config::{Environment, Invocation, ResolveInputs, resolve, resolve_worker};
    use std::{num::NonZeroU64, path::Path, sync::Mutex};

    #[derive(Default)]
    struct RecordingProvider(Mutex<Option<ProviderSettings>>);

    impl WorkerProvider for RecordingProvider {
        fn activate(
            &self,
            settings: ProviderSettings,
        ) -> Result<Box<dyn WorkerHost>, HostUnavailable> {
            *self.0.lock().unwrap() = Some(settings);
            Err(HostUnavailable)
        }
    }

    #[test]
    fn enabled_provider_receives_the_resolved_deadline_and_socket() {
        let provider = RecordingProvider::default();
        let settings = resolve_worker(
            ResolveInputs::default(),
            &Environment::default(),
            &Invocation {
                delivery_deadline_ms: NonZeroU64::new(75),
                ..Invocation::default()
            },
            None,
            Some(Path::new("/fixture/provider.sock")),
        )
        .unwrap();

        assert!(matches!(
            activate_provider(Some(&provider), &settings),
            Err(HostUnavailable)
        ));
        let provider_settings = provider.0.lock().unwrap().take().unwrap();
        assert_eq!(provider_settings.delivery_deadline_ms().get(), 75);
        assert_eq!(
            provider_settings.socket_path(),
            Some(Path::new("/fixture/provider.sock"))
        );
    }

    #[test]
    fn disabled_provider_requires_no_activation() {
        let settings = resolve(
            ResolveInputs::default(),
            &Environment::default(),
            &Invocation::default(),
        )
        .unwrap();

        assert!(matches!(activate_provider(None, &settings), Ok(None)));
    }
}
