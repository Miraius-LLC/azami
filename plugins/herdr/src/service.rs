//! Endpoint settings contributed to the managed Worker service.

use std::{env, os::unix::fs::FileTypeExt as _, path::Path};

use azami_plugin::{
    HostFuture, HostUnavailable, WorkerHost,
    worker::{WorkerEndpoint, WorkerEndpointError, WorkerServiceAdapter},
};

use crate::{HerdrWorkerProvider, herdr_socket_path};

pub struct ServiceAdapter;

impl WorkerServiceAdapter for ServiceAdapter {
    fn id(&self) -> &'static str {
        "herdr"
    }

    fn registered(
        &self,
        home: Option<&Path>,
        config: Option<&Path>,
    ) -> Result<bool, HostUnavailable> {
        crate::setup::registered(home, config)
    }

    fn endpoint(
        &self,
        home: Option<&Path>,
        config: Option<&Path>,
        read_overrides: bool,
    ) -> Result<Option<WorkerEndpoint>, WorkerEndpointError> {
        let explicit = read_overrides
            .then(|| env::var_os("HERDR_SOCKET_PATH"))
            .flatten()
            .filter(|value| !value.is_empty());
        let session = read_overrides
            .then(|| env::var_os("HERDR_SESSION"))
            .flatten();
        let source = if explicit.is_some() {
            "HERDR_SOCKET_PATH"
        } else if session.is_some() {
            "HERDR_SESSION"
        } else {
            "default"
        };
        herdr_socket_path(
            explicit.as_deref().map(Path::new),
            session.as_deref(),
            config,
            home,
        )
        .map(|path| {
            (source != "default"
                || path
                    .metadata()
                    .is_ok_and(|entry| entry.file_type().is_socket()))
            .then_some(WorkerEndpoint { path, source })
        })
        .map_err(|error| WorkerEndpointError {
            diagnostic: error.to_string(),
        })
    }

    fn invoking_target(&self) -> Option<String> {
        env::var("HERDR_PANE_ID").ok()
    }

    fn responds<'a>(&self, endpoint: &'a Path) -> HostFuture<'a, bool> {
        Box::pin(crate::observation::endpoint_responds(endpoint))
    }

    fn probe<'a>(
        &self,
        endpoint: &'a Path,
        expected_target: Option<&'a str>,
    ) -> HostFuture<'a, Result<bool, HostUnavailable>> {
        Box::pin(async move {
            let host = HerdrWorkerProvider::new(endpoint.to_owned())
                .host(None)
                .map_err(|_| HostUnavailable)?;
            let snapshot = host.observe().await?.initial;
            let target = expected_target.filter(|target| !target.trim().is_empty());
            Ok(target
                .is_none_or(|target| snapshot.panes.iter().any(|pane| pane.target.0 == target)))
        })
    }
}
