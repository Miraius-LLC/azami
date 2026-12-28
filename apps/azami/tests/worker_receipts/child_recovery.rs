use super::{
    CredentialScope, CredentialStore, CredentialTarget, OsKeyring, ServerListeners, managed_worker,
    receipt_database_url, receipt_server_binary, seed_receipt_worker, server_config, stop_server,
};
use azami_cli::{Language, service_message};
use azami_worker::hook_receipts::{Listener, ReceiptStore};
use managed_worker::tests::{RECOVERY_CHECKPOINT, RecoveryCheckpoint};
use rustix::process::{Pid, Signal, kill_process, test_kill_process};
use std::{
    fs,
    os::unix::fs::{MetadataExt as _, PermissionsExt as _, symlink},
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::UnixStream,
    sync::oneshot,
    task::JoinHandle,
    time::{sleep, timeout},
};

struct Host {
    _root: tempfile::TempDir,
    receipt: PathBuf,
    selected: PathBuf,
    stop: oneshot::Sender<()>,
    task: JoinHandle<Result<(), managed_worker::Error>>,
    server: JoinHandle<std::io::Result<()>>,
}

impl Host {
    async fn start() -> Self {
        Self::start_with_checkpoint(None).await
    }

    async fn start_with_checkpoint(
        checkpoint: Option<(RecoveryCheckpoint, oneshot::Sender<oneshot::Sender<()>>)>,
    ) -> Self {
        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let root = fs::canonicalize(directory.path()).unwrap();
        let home = root.join("home");
        let config = root.join("config");
        let data = root.join("data");
        let runtime = root.join("run");
        let state = root.join("state");
        for path in [&home, &config, &data, &runtime, &state] {
            fs::create_dir(path).unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
        }

        let listeners = ServerListeners::reserve();
        let origin = format!("http://{}", listeners.api_address());
        let database = receipt_database_url(&root, None).await;
        let server = listeners
            .start(&server_config(
                root.join("server.toml"),
                &database,
                &listeners,
            ))
            .await;
        let enrollment = seed_receipt_worker(&database, &origin).await;
        let target = CredentialTarget::new(&origin, CredentialScope::Worker).unwrap();
        CredentialStore::new(Some(data.join("azami/credentials")), OsKeyring)
            .save_enrollment(&target, Ok(enrollment.credential))
            .unwrap();
        azami_config::save_worker_origin(&config.join("azami/worker-origin"), &origin).unwrap();

        let selected = root.join("azami");
        symlink(receipt_server_binary(), &selected).unwrap();
        let plan = managed_worker::HostPlan {
            executable: selected.clone(),
            config: None,
            state,
            environment: [
                ("HOME", home.display().to_string()),
                ("PATH", "/usr/bin:/bin".into()),
                ("XDG_CONFIG_HOME", config.display().to_string()),
                ("XDG_DATA_HOME", data.display().to_string()),
                ("XDG_RUNTIME_DIR", runtime.display().to_string()),
            ]
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
            working_directory: home,
        };
        let receipt = runtime.join("azami-hooks/receipt.sock");
        let listener = Listener::bind(&receipt).unwrap();
        let store = ReceiptStore::open(&data, &origin).unwrap();
        let (stop, shutdown) = oneshot::channel();
        let task = tokio::spawn({
            let receipt = receipt.clone();
            let origin = format!("{origin}/");
            async move {
                let host = managed_worker::run_host(
                    plan,
                    &receipt,
                    listener,
                    store,
                    &origin,
                    None,
                    async {
                        let _ = shutdown.await;
                    },
                );
                match checkpoint {
                    Some((point, reached)) => {
                        RECOVERY_CHECKPOINT
                            .scope((point, std::cell::Cell::new(Some(reached))), host)
                            .await
                    }
                    None => host.await,
                }
            }
        });
        Self {
            _root: directory,
            receipt,
            selected,
            stop,
            task,
            server,
        }
    }

    async fn wait_status(
        &self,
        expected: &str,
        predicate: impl Fn(&managed_worker::Status) -> bool,
    ) -> managed_worker::Status {
        let mut last = None;
        timeout(Duration::from_secs(12), async {
            loop {
                assert!(
                    !self.task.is_finished(),
                    "host exited while waiting for {expected}"
                );
                last = managed_worker::status(&self.receipt, std::process::id()).await;
                if last.as_ref().is_some_and(&predicate) {
                    return last.take().unwrap();
                }
                sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .unwrap_or_else(|_| {
            panic!(
                "{expected}; last managed Worker status: {}",
                serde_json::to_value(last).unwrap()
            )
        })
    }

    fn inode(&self) -> u64 {
        fs::symlink_metadata(&self.receipt).unwrap().ino()
    }
}

fn process(status: &managed_worker::Status) -> Pid {
    Pid::from_raw(status.delivery_pid.unwrap().try_into().unwrap()).unwrap()
}

async fn wait_reaped(pid: Pid) {
    timeout(Duration::from_secs(5), async {
        while test_kill_process(pid).is_ok() {
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("the managed host did not reap its exited delivery child");
    assert_eq!(test_kill_process(pid), Err(rustix::io::Errno::SRCH));
}

pub(super) async fn owned_generation(socket: &Path) -> std::io::Result<Vec<u8>> {
    let mut stream = UnixStream::connect(socket).await?;
    let request = br#"{"kind":"probe"}"#;
    stream.write_u16(request.len().try_into().unwrap()).await?;
    stream.write_all(request).await?;
    if stream.read_u8().await? != 1 {
        return Err(std::io::ErrorKind::NotConnected.into());
    }
    let length = stream.read_u16().await?;
    assert!((1..=256).contains(&length));
    let mut generation = vec![0; usize::from(length)];
    stream.read_exact(&mut generation).await?;
    assert!(!std::str::from_utf8(&generation).unwrap().is_empty());
    let mut capabilities = [0; 3];
    stream.read_exact(&mut capabilities).await?;
    assert_eq!(capabilities[1], 1, "native Message capability");
    Ok(generation)
}

async fn admitted_generation(socket: &Path) -> Vec<u8> {
    timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(generation) = owned_generation(socket).await {
                return generation;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("the Worker did not make the admitted generation available to the delivery relay")
}

// The control listener handles one connection at a time. Its status reply on
// the next connection confirms the Install was queued while recovery paused.
async fn request_install_at_checkpoint(
    host: &Host,
    reached: oneshot::Receiver<oneshot::Sender<()>>,
    fingerprint: &str,
) {
    timeout(Duration::from_secs(10), async {
        let resume = reached
            .await
            .expect("host did not reach the recovery checkpoint");
        let pid = std::process::id();
        let mut installer = UnixStream::connect(managed_worker::installer_socket(&host.receipt))
            .await
            .unwrap();
        let request = serde_json::to_vec(&serde_json::json!({
            "version": 1, "host_pid": pid, "target": fingerprint
        }))
        .unwrap();
        installer
            .write_u32(request.len().try_into().unwrap())
            .await
            .unwrap();
        installer.write_all(&request).await.unwrap();
        assert!(managed_worker::status(&host.receipt, pid).await.is_some());
        resume.send(()).expect("host left the recovery checkpoint");
        let mut reply = vec![0; installer.read_u32().await.unwrap().try_into().unwrap()];
        installer.read_exact(&mut reply).await.unwrap();
        assert_eq!(reply, br#""child_unavailable""#);
    })
    .await
    .expect("the queued installer request did not finish");
}

#[tokio::test]
async fn refused_install_during_image_verification_keeps_recovery_pending() {
    verify_recovery_with_install_at(RecoveryCheckpoint::ImageVerified).await;
}

#[tokio::test]
async fn installer_waiting_at_second_exit_preserves_restart_guidance() {
    verify_recovery_with_install_at(RecoveryCheckpoint::SecondExitReaped).await;
}

async fn verify_recovery_with_install_at(point: RecoveryCheckpoint) {
    let (reached, checkpoint) = oneshot::channel();
    let mut checkpoint = Some(checkpoint);
    let host = Host::start_with_checkpoint(Some((point, reached))).await;
    let before = host
        .wait_status("initial delivery admission did not open", |status| {
            status.delivery_ready
        })
        .await;
    let owned = host.receipt.with_file_name("owned.sock");
    let generation = admitted_generation(&owned).await;
    let inode = host.inode();
    let initial = process(&before);
    kill_process(initial, Signal::KILL).unwrap();
    wait_reaped(initial).await;
    let fingerprint = before.running_fingerprint.as_deref().unwrap();
    if point == RecoveryCheckpoint::ImageVerified {
        request_install_at_checkpoint(&host, checkpoint.take().unwrap(), fingerprint).await;
    }

    let after = host
        .wait_status(
            "first child was reaped but delivery admission did not reopen",
            |status| status.delivery_ready && status.delivery_pid != before.delivery_pid,
        )
        .await;
    assert_eq!(after.running_fingerprint, before.running_fingerprint);
    assert_ne!(admitted_generation(&owned).await, generation);
    assert_eq!(
        host.inode(),
        inode,
        "the host's Receipt listener must survive"
    );

    let replacement = process(&after);
    kill_process(replacement, Signal::KILL).unwrap();
    wait_reaped(replacement).await;
    if point == RecoveryCheckpoint::SecondExitReaped {
        request_install_at_checkpoint(&host, checkpoint.take().unwrap(), fingerprint).await;
    }
    let stopped = host
        .wait_status(
            "the second child exit did not leave delivery stopped",
            |status| {
                !status.delivery_ready
                    && status.delivery_pid.is_none()
                    && status.admission.is_some_and(|admission| {
                        admission.state == managed_worker::AdmissionState::ChildRecoveryExhausted
                    })
            },
        )
        .await;
    let message = stopped.admission.unwrap().state.message();
    for language in [Language::English, Language::Japanese] {
        assert!(service_message(language, message).contains("azami worker restart"));
    }
    assert_eq!(host.inode(), inode);
    host.stop.send(()).unwrap();
    timeout(Duration::from_secs(12), host.task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    stop_server(host.server).await;
}

#[tokio::test]
async fn stop_request_prevents_recovery_of_the_exiting_child() {
    let host = Host::start().await;
    let before = host
        .wait_status("initial delivery admission did not open", |status| {
            status.delivery_ready
        })
        .await;
    let child = process(&before);
    kill_process(child, Signal::STOP).unwrap();
    let stopped_child = core::mem::DropGuard::new(child, |pid| {
        let _ = kill_process(pid, Signal::CONT);
    });

    let Host {
        _root,
        receipt,
        stop,
        task,
        server,
        ..
    } = host;
    stop.send(()).unwrap();
    timeout(Duration::from_secs(5), async {
        loop {
            if let Some(status) = managed_worker::status(&receipt, std::process::id()).await
                && status.admission.is_some_and(|admission| {
                    admission.state == managed_worker::AdmissionState::Stopping
                })
            {
                assert_eq!(status.delivery_pid, before.delivery_pid);
                assert!(!status.delivery_ready);
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("the host did not acknowledge stop before child exit");
    kill_process(child, Signal::KILL).unwrap();
    core::mem::DropGuard::dismiss(stopped_child);
    timeout(Duration::from_secs(12), task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    wait_reaped(child).await;
    assert!(!receipt.exists());
    stop_server(server).await;
}

#[tokio::test]
async fn unexpected_exit_does_not_start_a_changed_executable() {
    let host = Host::start().await;
    let running = host
        .wait_status("initial delivery admission did not open", |status| {
            status.delivery_ready
        })
        .await;
    let different_image = host.selected.with_file_name("different");
    fs::write(&different_image, "a different selected executable").unwrap();
    fs::rename(different_image, &host.selected).unwrap();

    let child = process(&running);
    kill_process(child, Signal::KILL).unwrap();
    wait_reaped(child).await;
    host.wait_status("a changed image did not leave delivery stopped", |status| {
        !status.delivery_ready
            && status.delivery_pid.is_none()
            && status.admission.is_some_and(|admission| {
                admission.state == managed_worker::AdmissionState::ChildRecoveryFailed
            })
    })
    .await;
    host.stop.send(()).unwrap();
    timeout(Duration::from_secs(12), host.task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    stop_server(host.server).await;
}
