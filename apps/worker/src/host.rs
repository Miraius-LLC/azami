use azami_config::ResolvedSettings;
use azami_plugin::{HostUnavailable, WorkerHost, WorkerProvider};

use crate::{activate_provider, observations::WorkerObservations};

/// An active provider and its initial local observation subscription.
pub struct ActiveHost {
    pub host: Box<dyn WorkerHost>,
    pub observations: WorkerObservations,
}

/// Start a configured provider and establish its initial observation view.
///
/// A disabled provider has no host or subscription. If activation or
/// observation fails, report the failure without returning a partial host.
pub async fn start_host(
    provider: Option<&dyn WorkerProvider>,
    settings: &ResolvedSettings<'_>,
) -> Result<Option<ActiveHost>, HostUnavailable> {
    let Some(host) = activate_provider(provider, settings)? else {
        return Ok(None);
    };
    let observations = WorkerObservations::subscribe(host.as_ref()).await?;
    Ok(Some(ActiveHost { host, observations }))
}
