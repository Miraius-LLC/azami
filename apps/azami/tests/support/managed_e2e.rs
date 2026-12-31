//! Launch the real supervisor without installing a login service.

use super::managed_worker::{self, HostPlan};
use azami_config::{CredentialScope, CredentialTarget};
use azami_worker::claude::{ClaudeHost, native_codex_root};
use azami_worker::hook_receipts::{Listener, ReceiptStore, socket_path_for_runtime};
use std::{collections::BTreeMap, path::PathBuf};

#[tokio::test]
#[ignore = "launched by the isolated worker/reconnect E2E scene"]
async fn managed_worker_e2e_process() {
    let root = PathBuf::from(std::env::var_os("AZAMI_E2E_MANAGED_ROOT").unwrap());
    let canonical_root = root.canonicalize().unwrap();
    assert!(
        canonical_root
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("aze-")
    );
    assert_eq!(std::env::var_os("HOME").unwrap(), root.join("home"));
    assert_eq!(
        std::env::var_os("XDG_RUNTIME_DIR").unwrap(),
        root.join("runtime")
    );
    assert_eq!(
        std::env::var_os("XDG_DATA_HOME").unwrap(),
        root.join("data")
    );
    let origin = std::env::var("AZAMI_SERVER_URL").unwrap();
    assert!(
        origin
            .strip_prefix("https://localhost:")
            .and_then(|port| port.parse::<u16>().ok())
            .is_some()
    );
    let receipt = socket_path_for_runtime(Some(&root.join("runtime"))).unwrap();
    if let Some(pid) = std::env::var_os("AZAMI_E2E_MANAGED_INSPECT") {
        let pid = pid.to_str().unwrap().parse().unwrap();
        let status = managed_worker::status(&receipt, pid).await.unwrap();
        println!(
            "E2E_MANAGED_STATUS {}",
            serde_json::to_string(&status).unwrap()
        );
        return;
    }
    let state = root.join("managed");
    std::fs::create_dir(&state).unwrap();
    let mut environment: BTreeMap<_, _> = [
        "HOME",
        "PATH",
        "TMPDIR",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_RUNTIME_DIR",
        "AZAMI_SERVER_URL",
        "SSL_CERT_FILE",
        "LANG",
    ]
    .into_iter()
    .map(|name| (name.into(), std::env::var(name).unwrap()))
    .collect();
    if let Ok(endpoint) = std::env::var("AZAMI_E2E_AGY_SERVER") {
        assert_eq!(PathBuf::from(&endpoint), root.join("agy.sock"));
        environment.insert("AZAMI_E2E_AGY_SERVER".into(), endpoint);
    }
    let listener = Listener::bind(&receipt).unwrap();
    let data = root.join("data/azami");
    let store = ReceiptStore::open(&data, &origin).unwrap();
    let target = CredentialTarget::new(&origin, CredentialScope::Worker).unwrap();
    let provider = ClaudeHost::new(None)
        .with_window_pins(receipt.with_file_name("claude-windows"), false)
        .with_native_codex_root(Some(native_codex_root(
            &receipt,
            &data.join("credentials"),
            target.origin().as_str(),
        )));
    let mut stop =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).unwrap();
    managed_worker::run_host(
        HostPlan {
            executable: root.join("bin/azami"),
            config: None,
            state,
            environment,
            working_directory: root,
        },
        &receipt,
        listener,
        store,
        &origin,
        Some(std::sync::Arc::new(provider)),
        async {
            let _ = stop.recv().await;
        },
    )
    .await
    .unwrap();
}
