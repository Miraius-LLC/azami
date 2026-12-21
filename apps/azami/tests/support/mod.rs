use std::{
    io,
    net::{SocketAddr, TcpListener},
    path::Path,
};

use azami_core::Hooks;
use azami_server::Config;
use tokio::task::JoinHandle;

/// Prepares an empty Ledger for tests that exercise Worker behavior after startup.
pub async fn migrate_fixture_ledger(database_url: &str) {
    azami_storage::Storage::open_ledger(database_url, azami_storage::MigrationMode::Explicit)
        .await
        .expect("fixture Ledger migration");
}

/// Retains the original listeners for the lifetime of a test, including restarts.
pub struct ServerListeners {
    api: TcpListener,
    health: TcpListener,
}

impl ServerListeners {
    pub fn reserve() -> Self {
        let bind = || {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            listener
        };
        Self {
            api: bind(),
            health: bind(),
        }
    }

    pub fn api_address(&self) -> SocketAddr {
        self.api.local_addr().unwrap()
    }

    pub fn health_address(&self) -> SocketAddr {
        self.health.local_addr().unwrap()
    }

    pub async fn start(&self, path: &Path) -> JoinHandle<io::Result<()>> {
        let listen = self.api_address().to_string();
        let config = Config::load(Some(path), Some(listen), None).unwrap();
        self.start_configured(config).await
    }

    pub async fn start_configured(&self, mut config: Config) -> JoinHandle<io::Result<()>> {
        let listen = self.api_address().to_string();
        config.set_formation_notice_renderer(formation_copy::for_server);
        let (started, mut ready) = tokio::sync::mpsc::unbounded_channel();
        let mut hooks = Hooks::default();
        hooks.server_started.add(
            0,
            Box::new(move |event| {
                let _ = started.send(event.listen.clone());
            }),
        );
        let clone_listener = |listener: &TcpListener| {
            tokio::net::TcpListener::from_std(listener.try_clone().unwrap()).unwrap()
        };
        let api = clone_listener(&self.api);
        let health = clone_listener(&self.health);
        let mut server = tokio::spawn(async move {
            azami_server::serve_with_listeners(config, &hooks, api, health).await
        });
        tokio::select! {
            biased;
            result = &mut server => panic!("server exited before readiness: {result:?}"),
            address = ready.recv() => assert_eq!(address.as_deref(), Some(listen.as_str())),
        }
        server
    }
}
#[path = "../../src/formation_copy.rs"]
mod formation_copy;
