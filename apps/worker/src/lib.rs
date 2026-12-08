//! Node Worker application surface for azami.

mod catalog;
mod connection;
mod delivery;
mod host;
mod member_credentials;
mod observations;

pub use catalog::product_catalog;
pub use connection::run_connection;
pub use delivery::{
    DeferralReason, DeliveryDisposition, DeliveryRoute, NativeDelivery, route_delivery,
};
pub use host::{ActiveHost, start_host};
pub use member_credentials::request_member_credential;
pub use observations::{WorkerObservations, verify_local_binding};

/// Shared server failure classification for this surface.
pub use azami_client::{ClientError as ServerFailure, RecoveryAction};

use azami_config::ResolvedSettings;
use azami_plugin::{HostUnavailable, ProviderSettings, WorkerHost, WorkerProvider};

/// Activate a provider selected by the Worker with its resolved delivery deadline.
///
/// A disabled provider is represented by `None` and receives no settings.
pub fn activate_provider(
    enabled: Option<&dyn WorkerProvider>,
    settings: &ResolvedSettings<'_>,
) -> Result<Option<Box<dyn WorkerHost>>, HostUnavailable> {
    enabled
        .map(|provider| {
            provider.activate(ProviderSettings::new(settings.delivery_deadline_ms.value))
        })
        .transpose()
}

#[cfg(test)]
mod tests {
    use super::*;
    use azami_config::{Environment, Invocation, ResolveInputs, resolve};
    use std::num::NonZeroU64;
    use std::sync::atomic::{AtomicU64, Ordering};

    #[derive(Default)]
    struct RecordingProvider(AtomicU64);

    impl WorkerProvider for RecordingProvider {
        fn activate(
            &self,
            settings: ProviderSettings,
        ) -> Result<Box<dyn WorkerHost>, HostUnavailable> {
            self.0
                .store(settings.delivery_deadline_ms().get(), Ordering::Relaxed);
            Err(HostUnavailable)
        }
    }

    #[test]
    fn enabled_provider_receives_the_resolved_deadline() {
        let provider = RecordingProvider::default();
        let settings = resolve(
            ResolveInputs::default(),
            &Environment::default(),
            &Invocation {
                delivery_deadline_ms: NonZeroU64::new(75),
                ..Invocation::default()
            },
        )
        .unwrap();

        assert!(matches!(
            activate_provider(Some(&provider), &settings),
            Err(HostUnavailable)
        ));
        assert_eq!(provider.0.load(Ordering::Relaxed), 75);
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
