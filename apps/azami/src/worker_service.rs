//! Owned Worker login services with shared installation and identity contracts.
//!
//! No manager output is forwarded: it can contain inherited environment values.
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use azami_cli::{
    Failure, Language, ServiceFailure as Error, SuccessReport, WorkerAction, quote_shell_word,
    write_json,
};
use azami_config::{
    Invocation, WORKER_PROVIDER_SOCKET_ENV, load_worker_deployment, resolve_worker,
};
use azami_plugin::worker::WorkerEndpoint;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{managed_worker::InstallOutcome, private_state::ExclusiveFileLock};

#[cfg(target_os = "macos")]
mod child_exit;
mod fixture_manager;
#[cfg(target_os = "macos")]
pub(super) mod logging;
mod restart_request;
mod systemd;
#[cfg(target_os = "macos")]
pub(super) use logging::{save_identity, start_from_environment as managed_start};
use restart_request::{OWNED_RESTART_REQUEST, atomic_write, directory, safe_path};
#[cfg(target_os = "linux")]
pub(super) use systemd::{managed_start, save_identity};

#[derive(Clone, Copy, PartialEq)]
enum Platform {
    Mac,
    Linux,
}

const LABEL: &str = "org.azami.worker";
const STOP_BUDGET: Duration = Duration::from_secs(30);
const MAX_RECORD: u64 = 128 * 1024;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    executable: PathBuf,
    config: Option<PathBuf>,
    working_directory: PathBuf,
    provider_socket: Option<PathBuf>,
    provider_source: String,
    environment: BTreeMap<String, String>,
}

#[derive(Clone, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema: u32,
    label: String,
    plist_sha256: String,
    plan: Plan,
    // The manager continues to launch the host using the original definition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    worker_path: Option<String>,
}

impl Manifest {
    fn worker_plan(&self) -> Plan {
        let mut plan = self.plan.clone();
        if let Some(path) = &self.worker_path {
            plan.environment.insert("PATH".into(), path.clone());
        }
        plan
    }
}

#[derive(Clone)]
struct Paths {
    platform: Platform,
    uid: u32,
    label: String,
    home: PathBuf,
    state: PathBuf,
    plist: PathBuf,
}

impl Paths {
    fn new(home: PathBuf, uid: u32, label: String) -> Self {
        if cfg!(target_os = "linux") {
            let mut paths = Self::linux(home, uid);
            if let Some(config) = std::env::var_os("XDG_CONFIG_HOME") {
                paths.plist = PathBuf::from(config).join("systemd/user/azami-worker.service");
            }
            return paths;
        }
        Self {
            platform: Platform::Mac,
            state: home.join("Library/Application Support/azami").join(&label),
            plist: home
                .join("Library/LaunchAgents")
                .join(format!("{label}.plist")),
            home,
            uid,
            label,
        }
    }
    fn linux(home: PathBuf, uid: u32) -> Self {
        Self {
            platform: Platform::Linux,
            uid,
            label: "azami-worker.service".into(),
            state: home.join(".local/state/azami/worker"),
            plist: home.join(".config/systemd/user/azami-worker.service"),
            home,
        }
    }
    fn target(&self) -> String {
        format!("gui/{}/{}", self.uid, self.label)
    }
    fn domain(&self) -> String {
        if self.label == "org.azami.test.worker" && azami_config::TEST_FIXTURES_ENABLED {
            return format!("fixture/{}", std::process::id());
        }
        format!("gui/{}", self.uid)
    }
    fn manifest(&self) -> PathBuf {
        self.state.join("ownership.json")
    }
    fn adapter_update(&self) -> PathBuf {
        self.state.join("adapter-update.json")
    }
    fn log(&self, name: &str) -> PathBuf {
        self.state.join(format!("{name}.log"))
    }
}

#[derive(Clone, Debug, Default)]
struct Job {
    path: PathBuf,
    arguments: Vec<String>,
    pid: Option<u32>,
    state: String,
}

trait Manager {
    fn inspect(&self, paths: &Paths) -> Result<Option<Job>, Error>;
    fn inspect_update(&self, paths: &Paths) -> Result<Option<Job>, Error> {
        self.inspect(paths)
    }
    fn action(&self, args: &[String]) -> Result<(), Error>;
    fn linger(&self, _paths: &Paths) -> Result<Option<bool>, Error> {
        Ok(None)
    }
    fn enabled(&self, _paths: &Paths) -> Result<Option<bool>, Error> {
        Ok(None)
    }
}

struct Launchctl;

fn wait_for_child(
    child: &mut std::process::Child,
    budget: Duration,
) -> std::io::Result<std::process::ExitStatus> {
    let deadline = Instant::now() + budget;
    #[cfg(target_os = "macos")]
    let result = child_exit::wait(child, deadline);
    #[cfg(not(target_os = "macos"))]
    let result = (|| {
        loop {
            if let Some(status) = child.try_wait()? {
                return Ok(status);
            }
            if Instant::now() >= deadline {
                return Err(std::io::ErrorKind::TimedOut.into());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

impl Launchctl {
    fn output(&self, args: &[String]) -> Result<(bool, i32, String), Error> {
        // A private temporary file prevents a full pipe from blocking wait, and
        // bounds memory when launchctl prints a job's environment.
        let output = tempfile::tempfile().map_err(|_| Error::OperationFailed)?;
        let mut child = Command::new("/bin/launchctl")
            .args(args)
            .stdin(Stdio::null())
            .stdout(output.try_clone().map_err(|_| Error::OperationFailed)?)
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| Error::ManagerUnavailable)?;
        // kickstart can wait for launchd's default ten-second spawn throttle.
        // Inspection remains short; allow startup requests bounded headroom.
        let budget = if args
            .first()
            .is_some_and(|arg| matches!(arg.as_str(), "kickstart" | "bootstrap"))
        {
            Duration::from_secs(20)
        } else {
            Duration::from_secs(10)
        };
        let status = wait_for_child(&mut child, budget).map_err(|error| {
            if error.kind() == std::io::ErrorKind::TimedOut {
                Error::ManagerUnavailable
            } else {
                Error::OperationFailed
            }
        })?;
        use std::io::{Seek, SeekFrom};
        let mut output = output;
        output
            .seek(SeekFrom::Start(0))
            .map_err(|_| Error::OperationFailed)?;
        let mut text = String::new();
        output
            .take(MAX_RECORD)
            .read_to_string(&mut text)
            .map_err(|_| Error::OperationFailed)?;
        Ok((status.success(), status.code().unwrap_or(-1), text))
    }
}

impl Manager for Launchctl {
    fn inspect(&self, paths: &Paths) -> Result<Option<Job>, Error> {
        let (ok, code, text) = self.output(&["print".into(), paths.target()])?;
        if !ok {
            // A missing job is only meaningful in a live GUI bootstrap domain.
            if matches!(code, 3 | 113) && self.output(&["print".into(), paths.domain()])?.0 {
                return Ok(None);
            }
            return Err(Error::ManagerUnavailable);
        }
        parse_job(&text).map(Some)
    }
    fn enabled(&self, paths: &Paths) -> Result<Option<bool>, Error> {
        let (ok, _, text) = self.output(&["print-disabled".into(), paths.domain()])?;
        if !ok {
            return Err(Error::ManagerUnavailable);
        }
        Ok(launchd_enabled(&text, &paths.label))
    }
    fn action(&self, args: &[String]) -> Result<(), Error> {
        if self.output(args)?.0 {
            Ok(())
        } else {
            Err(Error::OperationFailed)
        }
    }
}

fn launchd_enabled(text: &str, label: &str) -> Option<bool> {
    let prefix = format!("\"{label}\" => ");
    match text
        .lines()
        .find_map(|line| line.trim().strip_prefix(&prefix))
    {
        Some("disabled") => Some(false),
        Some("enabled") | None => Some(true),
        Some(_) => None,
    }
}

fn parse_job(text: &str) -> Result<Job, Error> {
    let mut job = Job::default();
    let mut arguments = false;
    let mut depth = 0_u32;
    for line in text.lines().map(str::trim) {
        if arguments {
            if line == "}" {
                arguments = false;
                depth = depth.saturating_sub(1);
            } else {
                job.arguments.push(line.into());
            }
            continue;
        }
        if line == "}" {
            depth = depth.saturating_sub(1);
            continue;
        }
        if line.ends_with(" = {") || line.ends_with(" => {") {
            arguments = depth == 1 && line == "arguments = {";
            depth += 1;
            continue;
        }
        if depth != 1 {
            continue;
        } else if let Some(path) = line.strip_prefix("path = ") {
            if job.path.is_empty() {
                job.path = path.into();
            }
        } else if let Some(pid) = line.strip_prefix("pid = ") {
            job.pid = pid.parse().ok();
        } else if let Some(state) = line.strip_prefix("state = ") {
            job.state = match state {
                "running" => "running",
                "not running" | "exited" | "waiting" => "stopped",
                _ => "unknown",
            }
            .into();
        }
    }
    if !job.path.is_absolute() || job.arguments.is_empty() {
        return Err(Error::DefinitionConflict);
    }
    Ok(job)
}

fn read_private(path: &Path, uid: u32) -> Result<Option<Vec<u8>>, Error> {
    if !safe_path(path, uid, false, true)? {
        return Ok(None);
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(nix::libc::O_NOFOLLOW)
        .open(path)
        .map_err(|_| Error::OperationFailed)?;
    if file.metadata().map_err(|_| Error::OperationFailed)?.len() > MAX_RECORD {
        return Err(Error::DefinitionConflict);
    }
    let mut bytes = Vec::new();
    file.take(MAX_RECORD)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::OperationFailed)?;
    Ok(Some(bytes))
}

fn create_new_file(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    let mut file =
        tempfile::NamedTempFile::new_in(path.parent().ok_or(Error::ConfigurationInvalid)?)
            .map_err(|_| Error::OperationFailed)?;
    file.write_all(bytes)
        .and_then(|()| file.as_file().sync_all())
        .map_err(|_| Error::OperationFailed)?;
    file.persist_noclobber(path).map_err(|error| {
        if error.error.kind() == std::io::ErrorKind::AlreadyExists {
            Error::DefinitionConflict
        } else {
            Error::OperationFailed
        }
    })?;
    Ok(())
}

const OWNED_RESTART_RECORDS: &str = "owned-restart-launches";

fn take_owned_restart_file(name: &str, accept: impl FnOnce(&[u8]) -> bool) -> Option<Vec<u8>> {
    let paths = service_paths().ok()?;
    let recovery = paths.state.join("recovery");
    if !safe_path(&paths.state, paths.uid, true, true).ok()?
        || !safe_path(&recovery, paths.uid, true, true).ok()?
    {
        return None;
    }
    let path = recovery.join(name);
    let data = read_private(&path, paths.uid).ok()??;
    if !accept(&data) {
        return None;
    }
    fs::remove_file(path).ok()?;
    Some(data)
}

pub(super) fn take_owned_restart_request() -> bool {
    take_owned_restart_file(OWNED_RESTART_REQUEST, |data| {
        let Ok((issued, host, expected_birth)) =
            serde_json::from_slice::<(u64, u32, std::num::NonZeroU64)>(data)
        else {
            return false;
        };
        let recent = azami_client::suspend_aware_now()
            .and_then(|now| now.as_secs().checked_sub(issued))
            .is_some_and(|age| age < 60);
        if !recent {
            return false;
        }
        let uid = nix::unistd::Uid::effective().as_raw();
        let mut pid = std::process::id();
        for _ in 0..8 {
            let Some((birth, parent)) = azami_plugin::unix_process::process_stamp(pid, uid) else {
                return false;
            };
            if pid == host {
                return birth == expected_birth;
            }
            pid = parent;
        }
        false
    })
    .is_some()
}

pub(super) fn take_owned_restart_records(accept: impl FnOnce(&[u8]) -> bool) -> Option<Vec<u8>> {
    take_owned_restart_file(OWNED_RESTART_RECORDS, accept)
}

pub(super) fn save_owned_restart_records(bytes: &[u8]) -> Result<(), Failure> {
    let paths = service_paths()?;
    let recovery = paths.state.join("recovery");
    directory(&paths.state, paths.uid, true).map_err(Failure::Service)?;
    directory(&recovery, paths.uid, true).map_err(Failure::Service)?;
    atomic_write(&recovery.join(OWNED_RESTART_RECORDS), bytes).map_err(Failure::Service)
}

/// Retain the moved file permanently: even an edit through an open descriptor
/// after the move must survive. Never inspect and then delete a retired file.
fn retain_file(paths: &Paths, original: &Path) -> Result<Option<PathBuf>, Error> {
    let recovery = paths.state.join("recovery");
    directory(&recovery, paths.uid, true)?;
    let directory = tempfile::Builder::new()
        .prefix("removed-")
        .tempdir_in(&recovery)
        .map_err(|_| Error::OperationFailed)?;
    let held = directory
        .path()
        .join(original.file_name().ok_or(Error::ConfigurationInvalid)?);
    match fs::rename(original, &held) {
        Ok(()) => {
            let _ = directory.keep();
            Ok(Some(held))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(Error::OperationFailed),
    }
}

fn lock(paths: &Paths) -> Result<ExclusiveFileLock, Error> {
    validate_paths(paths)?;
    directory(&paths.state, paths.uid, true)?;
    let path = paths.state.join("operation.lock");
    safe_path(&path, paths.uid, false, true)?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(nix::libc::O_NOFOLLOW)
        .open(path)
        .map_err(|_| Error::OperationFailed)?;
    ExclusiveFileLock::try_acquire(file).map_err(|_| Error::OperationFailed)
}

fn arguments(_paths: &Paths, plan: &Plan) -> Result<Vec<String>, Error> {
    let mut args = vec!["/usr/bin/env".into(), "-i".into()];
    for (key, value) in &plan.environment {
        args.push(format!("{key}={value}"));
    }
    args.push(format!(
        "AZAMI_WORKER_SERVICE_STATE={}",
        string(&_paths.state)?
    ));
    args.push(string(&plan.executable)?);
    args.extend(["worker".into(), "start".into()]);
    if let Some(config) = &plan.config {
        args.extend(["--config".into(), string(config)?]);
    }
    Ok(args)
}

fn string(path: &Path) -> Result<String, Error> {
    let text = path.to_str().ok_or(Error::ConfigurationInvalid)?;
    if text.chars().any(char::is_control) {
        return Err(Error::ConfigurationInvalid);
    }
    Ok(text.into())
}

fn xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn plist(paths: &Paths, plan: &Plan) -> Result<Vec<u8>, Error> {
    if paths.platform == Platform::Linux {
        return systemd::unit(paths, plan);
    }
    let args = arguments(paths, plan)?
        .iter()
        .map(|arg| format!("<string>{}</string>", xml(arg)))
        .collect::<String>();
    Ok(format!(r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>Label</key><string>{}</string>
<key>ProgramArguments</key><array>{args}</array>
<key>WorkingDirectory</key><string>{}</string>
<key>RunAtLoad</key><true/>
<key>KeepAlive</key><false/>
<key>ExitTimeOut</key><integer>30</integer>
<key>Umask</key><integer>63</integer>
<key>StandardOutPath</key><string>/dev/null</string>
<key>StandardErrorPath</key><string>{}</string>
</dict></plist>
"#, xml(&paths.label), xml(&string(&plan.working_directory)?), xml(&string(&paths.log("startup"))?)).into_bytes())
}

fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn validate_paths(paths: &Paths) -> Result<(), Error> {
    safe_path(&paths.home, paths.uid, true, false)?;
    for path in [
        &paths.state,
        paths.plist.parent().ok_or(Error::ConfigurationInvalid)?,
    ] {
        for ancestor in path.ancestors().take_while(|path| *path != paths.home) {
            if !ancestor.starts_with(&paths.home) {
                if paths.platform != Platform::Linux || !ancestor.is_absolute() {
                    return Err(Error::ConfigurationInvalid);
                }
                if let Ok(metadata) = fs::symlink_metadata(ancestor) {
                    let owner = metadata.uid();
                    let unsafe_ancestor = || Error::ConfigurationAncestorUnsafe {
                        path: format!("{ancestor:?}"),
                    };
                    if owner != paths.uid && owner != 0 {
                        return Err(unsafe_ancestor());
                    }
                    safe_path(ancestor, owner, true, false).map_err(|error| match error {
                        Error::DefinitionConflict | Error::DirectoryWritable { .. }
                            if owner != paths.uid =>
                        {
                            unsafe_ancestor()
                        }
                        other => other,
                    })?;
                }
                continue;
            }
            safe_path(ancestor, paths.uid, true, ancestor == paths.state)?;
        }
    }
    Ok(())
}

fn owned(paths: &Paths, manager: &impl Manager) -> Result<(Option<Manifest>, Option<Job>), Error> {
    inspect_owned(paths, manager, false)
}

fn inspect_owned(
    paths: &Paths,
    manager: &impl Manager,
    allow_unmanaged_setup: bool,
) -> Result<(Option<Manifest>, Option<Job>), Error> {
    validate_paths(paths)?;
    // Read-only status never creates files. Validate ancestors before opening.
    if paths.state.exists() {
        safe_path(&paths.state, paths.uid, true, true)?;
    }
    if let Some(parent) = paths.plist.parent() {
        safe_path(parent, paths.uid, true, false)?;
    }
    let manifest = read_manifest(paths)?;
    if paths.platform == Platform::Linux {
        systemd::check_link_ownership(paths, manifest.is_some())?;
    }
    let saved = read_private(&paths.plist, paths.uid)?;
    let job = match manager.inspect(paths) {
        Err(Error::ManagerUnavailable)
            if allow_unmanaged_setup
                && paths.platform == Platform::Linux
                && manifest.is_none()
                && saved.is_none() =>
        {
            None
        }
        result => result?,
    };
    match manifest.as_ref() {
        None if saved.is_some() || job.is_some() => return Err(Error::DefinitionConflict),
        Some(manifest) => {
            let expected = plist(paths, &manifest.plan)?;
            if manifest.schema != 1
                || manifest.label != paths.label
                || manifest.plist_sha256 != digest(&expected)
                || saved.as_ref().is_some_and(|bytes| bytes != &expected)
                || job.as_ref().is_some_and(|job| {
                    job.path != paths.plist
                        || arguments(paths, &manifest.plan).ok().as_ref() != Some(&job.arguments)
                })
            {
                return Err(Error::DefinitionConflict);
            }
        }
        None => {}
    }
    Ok((manifest, job))
}

fn read_manifest(paths: &Paths) -> Result<Option<Manifest>, Error> {
    read_private(&paths.manifest(), paths.uid)?
        .map(|bytes| serde_json::from_slice(&bytes).map_err(|_| Error::DefinitionConflict))
        .transpose()
}

pub(crate) fn managed_plan(
    language: Language,
) -> Result<Option<crate::managed_worker::HostPlan>, Error> {
    let Some(state) = std::env::var_os("AZAMI_WORKER_SERVICE_STATE") else {
        return Ok(None);
    };
    let home = std::env::var_os("HOME").ok_or(Error::ConfigurationInvalid)?;
    let paths = Paths::new(
        home.into(),
        nix::unistd::Uid::effective().as_raw(),
        LABEL.into(),
    );
    if paths.state != state {
        return Err(Error::ConfigurationInvalid);
    }
    load_host_plan(
        &paths,
        |key| std::env::var_os(key),
        |key| eprintln!("{}", azami_cli::service_message(language, key)),
    )
    .map(Some)
}

fn load_host_plan(
    paths: &Paths,
    environment: impl Fn(&str) -> Option<OsString>,
    pending: impl FnOnce(&'static str),
) -> Result<crate::managed_worker::HostPlan, Error> {
    let manifest = systemd::validate_managed_start(paths)?;
    for key in [WORKER_PROVIDER_SOCKET_ENV, ADAPTER_DISABLED] {
        if environment(key).as_deref() != manifest.plan.environment.get(key).map(OsStr::new) {
            return Err(Error::AdapterRestartRequired);
        }
    }
    let mut plan = manifest.worker_plan();
    let approved =
        desired_plan(paths, &manifest.plan).is_ok_and(|desired| desired == manifest.plan);
    // The delivery child already retries observation of an approved endpoint.
    if !approved {
        set_adapter(&mut plan, None, "pending")?;
        pending("adapter-start-pending");
    }
    Ok(crate::managed_worker::HostPlan {
        executable: plan.executable,
        config: plan.config,
        state: paths.state.clone(),
        working_directory: plan.working_directory,
        environment: plan.environment,
    })
}

fn saved_receipt_socket(plan: &Plan) -> Result<PathBuf, Error> {
    azami_worker::hook_receipts::socket_path_for_runtime(
        plan.environment.get("XDG_RUNTIME_DIR").map(Path::new),
    )
    .map_err(|_| Error::ConfigurationInvalid)
}

fn checked_service_receipt_socket(plan: &Plan, saved: bool) -> Result<PathBuf, Error> {
    crate::validate_receipt_socket_path(saved_receipt_socket(plan)?, saved)
}

fn receipt_running(socket: &Path) -> Result<bool, Error> {
    azami_worker::hook_receipts::worker_running(socket).map_err(|_| Error::DefinitionConflict)
}

fn prepare_logs(paths: &Paths) -> Result<(), Error> {
    if paths.platform == Platform::Linux {
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    logging::prepare_startup(paths)?;
    for stream in ["stdout", "stderr"] {
        for suffix in ["", ".1"] {
            let path = paths.state.join(format!("{stream}.log{suffix}"));
            if !safe_path(&path, paths.uid, false, true)? {
                OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open(path)
                    .map_err(|_| Error::OperationFailed)?;
            }
        }
    }
    Ok(())
}

fn prepare_files(paths: &Paths, plan: &Plan) -> Result<(), Error> {
    directory(
        paths.plist.parent().ok_or(Error::ConfigurationInvalid)?,
        paths.uid,
        false,
    )?;
    prepare_logs(paths)?;
    let content = plist(paths, plan)?;
    let expected = Manifest {
        schema: 1,
        label: paths.label.clone(),
        plist_sha256: digest(&content),
        plan: plan.clone(),
        worker_path: None,
    };
    match read_private(&paths.manifest(), paths.uid)? {
        Some(existing) => {
            let existing: Manifest =
                serde_json::from_slice(&existing).map_err(|_| Error::DefinitionConflict)?;
            if existing.schema != expected.schema
                || existing.label != expected.label
                || existing.plist_sha256 != expected.plist_sha256
                || existing.plan != expected.plan
            {
                return Err(Error::DefinitionConflict);
            }
        }
        None => {
            let record =
                serde_json::to_vec_pretty(&expected).map_err(|_| Error::OperationFailed)?;
            create_new_file(&paths.manifest(), &record)?;
        }
    }
    create_new_file(&paths.plist, &content)
}

fn save_worker_path(paths: &Paths, manifest: &mut Manifest, path: String) -> Result<(), Error> {
    manifest.worker_path = (manifest.plan.environment.get("PATH") != Some(&path)).then_some(path);
    let record = serde_json::to_vec_pretty(manifest).map_err(|_| Error::OperationFailed)?;
    if record.len() as u64 > MAX_RECORD {
        return Err(Error::ConfigurationInvalid);
    }
    atomic_write(&paths.manifest(), &record)
}

async fn stop_process(
    paths: &Paths,
    manager: &impl Manager,
    budget: Duration,
    expected: Option<&Manifest>,
) -> Result<(), Error> {
    let (current, job) = owned(paths, manager)?;
    if expected.is_some_and(|saved| current.as_ref() != Some(saved)) {
        return Err(Error::DefinitionConflict);
    }
    let Some(job) = job else {
        return Ok(());
    };
    let Some(pid) = job.pid else {
        return if job.state == "stopped" {
            Ok(())
        } else {
            Err(Error::ManagerUnavailable)
        };
    };
    #[cfg(target_os = "macos")]
    let mut exit = azami_plugin::unix_process::process_stamp(pid, paths.uid)
        .and_then(|(birth, _)| child_exit::ExitWatch::for_worker(pid, paths.uid, birth));
    #[cfg(not(target_os = "macos"))]
    let _ = pid;
    manager.action(&["kill".into(), "SIGTERM".into(), paths.target()])?;
    let deadline = Instant::now() + budget;
    loop {
        let observed = owned(paths, manager)?.1;
        if observed
            .as_ref()
            .is_some_and(|job| job.pid.is_none() && job.state != "stopped")
        {
            return Err(Error::ManagerUnavailable);
        }
        let now = Instant::now();
        if now >= deadline {
            return Err(Error::StopTimeout);
        }
        let Some(observed_pid) = observed.and_then(|job| job.pid) else {
            return Ok(());
        };
        let next_check = deadline.min(now + Duration::from_millis(100));
        #[cfg(target_os = "macos")]
        if observed_pid == pid
            && let Some(mut watch) = exit.take()
        {
            match tokio::task::spawn_blocking(move || {
                watch.wait(next_check).map(|exited| (exited, watch))
            })
            .await
            {
                Ok(Ok((true, _))) => continue,
                Ok(Ok((false, watch))) => exit = Some(watch),
                _ => {}
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = observed_pid;
        tokio::time::sleep_until(next_check.into()).await;
    }
}

async fn stop(paths: &Paths, manager: &impl Manager, budget: Duration) -> Result<(), Error> {
    stop_process(paths, manager, budget, None).await?;
    if manager.inspect(paths)?.is_some() {
        manager.action(&["bootout".into(), paths.target()])?;
    }
    if manager.inspect(paths)?.is_some() {
        return Err(Error::OperationFailed);
    }
    Ok(())
}

async fn start(paths: &Paths, manager: &impl Manager) -> Result<Option<(Manifest, Job)>, Error> {
    if paths.platform == Platform::Linux {
        systemd::start(paths, manager).await?;
        return Ok(None);
    }
    let (manifest, job) = owned(paths, manager)?;
    let manifest = manifest.ok_or(Error::ConfigurationInvalid)?;
    if let Some(job) = job {
        return Ok(Some((manifest, job)));
    }
    if receipt_running(&checked_service_receipt_socket(&manifest.plan, true)?)? {
        return Err(Error::ForegroundWorker);
    }
    prepare_logs(paths)?;
    if manager.enabled(paths)? == Some(false) {
        manager.action(&["enable".into(), paths.target()])?;
    }
    manager
        .action(&["bootstrap".into(), paths.domain(), string(&paths.plist)?])
        .map_err(|_| Error::StartFailed)?;
    wait_started(paths, manager).await.map(Some)
}

async fn wait_started(paths: &Paths, manager: &impl Manager) -> Result<(Manifest, Job), Error> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let (Some(manifest), Some(job)) = owned(paths, manager)?
            && job.pid.is_some()
        {
            return Ok((manifest, job));
        }
        if Instant::now() >= deadline {
            return Err(Error::StartFailed);
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct AdapterUpdate {
    previous: Manifest,
    next: Manifest,
    #[serde(default)]
    starting: bool,
}

fn read_update(paths: &Paths) -> Result<Option<AdapterUpdate>, Error> {
    if !safe_path(&paths.state, paths.uid, true, true)? {
        return Ok(None);
    }
    read_private(&paths.adapter_update(), paths.uid)?
        .map(|bytes| serde_json::from_slice(&bytes).map_err(|_| Error::DefinitionConflict))
        .transpose()
}

fn validate_update(
    paths: &Paths,
    manager: &impl Manager,
    update: &AdapterUpdate,
) -> Result<(Vec<u8>, Option<Job>), Error> {
    validate_paths(paths)?;
    safe_path(&paths.state, paths.uid, true, true)?;
    safe_path(
        paths.plist.parent().ok_or(Error::ConfigurationInvalid)?,
        paths.uid,
        true,
        false,
    )?;
    let previous = plist(paths, &update.previous.plan)?;
    let next = plist(paths, &update.next.plan)?;
    if update.previous.schema != 1
        || update.next.schema != 1
        || update.previous.label != paths.label
        || update.next.label != paths.label
        || update.previous.plist_sha256 != digest(&previous)
        || update.next.plist_sha256 != digest(&next)
    {
        return Err(Error::DefinitionConflict);
    }
    let mut expected = update.previous.plan.clone();
    set_adapter(
        &mut expected,
        update.next.plan.provider_socket.clone(),
        &update.next.plan.provider_source,
    )?;
    if expected != update.next.plan || update.previous.worker_path != update.next.worker_path {
        return Err(Error::DefinitionConflict);
    }
    let manifest = read_private(&paths.manifest(), paths.uid)?
        .and_then(|bytes| serde_json::from_slice::<Manifest>(&bytes).ok())
        .ok_or(Error::DefinitionConflict)?;
    let definition = read_private(&paths.plist, paths.uid)?.ok_or(Error::DefinitionConflict)?;
    if (manifest != update.previous && manifest != update.next)
        || (definition != previous && definition != next)
    {
        return Err(Error::DefinitionConflict);
    }
    if paths.platform == Platform::Linux {
        systemd::check_link_ownership(paths, true)?;
    }
    let job = manager.inspect_update(paths)?;
    if let Some(job) = &job {
        let previous_args = arguments(paths, &update.previous.plan)?;
        let next_args = arguments(paths, &update.next.plan)?;
        let verified = job.path == paths.plist
            && if job.pid.is_some() {
                update.starting
                    && manifest == update.next
                    && definition == next
                    && job.state == "running"
                    && job.arguments == next_args
            } else {
                matches!(job.state.as_str(), "stopped" | "failed")
                    && (job.arguments == previous_args || job.arguments == next_args)
            };
        if !verified {
            return Err(Error::DefinitionConflict);
        }
    }
    Ok((next, job))
}

fn write_record(path: &Path, value: &impl Serialize) -> Result<(), Error> {
    let bytes = serde_json::to_vec_pretty(value).map_err(|_| Error::OperationFailed)?;
    if bytes.len() as u64 > MAX_RECORD {
        return Err(Error::ConfigurationInvalid);
    }
    atomic_write(path, &bytes)
}

fn replace_update_definition(
    paths: &Paths,
    manager: &impl Manager,
    stopped_job: Option<&Job>,
    manifest: &Manifest,
    definition: &[u8],
) -> Result<(), Error> {
    if stopped_job.is_some_and(|job| job.pid.is_some()) {
        return Err(Error::AdapterRestartRequired);
    }
    if paths.platform == Platform::Mac && stopped_job.is_some() {
        manager.action(&["bootout".into(), paths.target()])?;
        if manager.inspect(paths)?.is_some() {
            return Err(Error::AdapterRestartRequired);
        }
    }
    atomic_write(&paths.plist, definition)?;
    write_record(&paths.manifest(), manifest)?;
    if paths.platform == Platform::Linux {
        systemd::reload_updated_definition(paths, manager)
            .map_err(|_| Error::AdapterRestartRequired)?;
    }
    owned(paths, manager)?;
    Ok(())
}

async fn finish_update(
    paths: &Paths,
    manager: &impl Manager,
    mut update: AdapterUpdate,
) -> Result<(), Error> {
    let (definition, job) = validate_update(paths, manager, &update)?;
    if job.as_ref().is_some_and(|job| job.pid.is_some()) {
        return Ok(());
    }
    replace_update_definition(paths, manager, job.as_ref(), &update.next, &definition)?;
    // Permit the next definition to start. Status retires the record after
    // the managed delivery child confirms the settings it is using.
    update.starting = true;
    write_record(&paths.adapter_update(), &update)?;
    let started = if paths.platform == Platform::Linux {
        systemd::start_updated(paths, manager).await
    } else {
        start(paths, manager).await.map(|_| ())
    };
    started.map_err(|error| match error {
        Error::StartFailed => Error::AdapterStartFailed,
        other => other,
    })
}

async fn restore_update(
    paths: &Paths,
    manager: &impl Manager,
    update: &AdapterUpdate,
) -> Result<(), Error> {
    let (_, mut job) = validate_update(paths, manager, update)?;
    if job.as_ref().is_some_and(|job| job.pid.is_some()) {
        stop_for_restart(paths, manager, job.as_ref()).await?;
        (_, job) = validate_update(paths, manager, update)?;
    }
    replace_update_definition(
        paths,
        manager,
        job.as_ref(),
        &update.previous,
        &plist(paths, &update.previous.plan)?,
    )?;
    fs::remove_file(paths.adapter_update()).map_err(|_| Error::OperationFailed)
}

// Follow links only from checked directories, and use the same descriptor
// for the final ownership check and read.
fn open_approval(path: &Path, uid: u32) -> Result<Option<File>, Error> {
    use rustix::{
        fs::{self as unix, AtFlags, FileType, Mode, OFlags},
        io::Errno,
    };
    use std::{collections::VecDeque, os::unix::ffi::OsStrExt as _};

    let unsafe_approval = || Error::AdapterApprovalUnsafe {
        path: format!("{path:?}"),
    };
    if !path.is_absolute() {
        return Err(unsafe_approval());
    }
    let root = File::open("/").map_err(|_| unsafe_approval())?;
    let metadata = root.metadata().map_err(|_| unsafe_approval())?;
    if metadata.uid() != 0 || metadata.mode() & 0o022 != 0 {
        return Err(unsafe_approval());
    }
    let mut directories = vec![root];
    let mut components: VecDeque<_> = path
        .components()
        .map(|component| component.as_os_str().to_owned())
        .collect();
    let mut links = 0;
    let mut linked_file = false;
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
    while let Some(name) = components.pop_front() {
        match name.as_os_str() {
            name if name == "/" => {
                directories.truncate(1);
                continue;
            }
            name if name == "." => continue,
            name if name == ".." => {
                if directories.len() > 1 {
                    directories.pop();
                }
                continue;
            }
            _ => {}
        }
        let parent = directories.last().expect("approval walk retains its root");
        let entry = match unix::statat(parent, &name, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(entry) => entry,
            Err(Errno::NOENT) if !linked_file => return Ok(None),
            Err(_) => return Err(unsafe_approval()),
        };
        if FileType::from_raw_mode(entry.st_mode) == FileType::Symlink {
            links += 1;
            if links > 40 || (entry.st_uid != 0 && entry.st_uid != uid) {
                return Err(unsafe_approval());
            }
            linked_file |= components.is_empty();
            let target =
                unix::readlinkat(parent, &name, Vec::new()).map_err(|_| unsafe_approval())?;
            for component in Path::new(OsStr::from_bytes(target.to_bytes()))
                .components()
                .rev()
            {
                components.push_front(component.as_os_str().to_owned());
            }
            continue;
        }
        let directory = !components.is_empty();
        let flags = if directory {
            flags | OFlags::DIRECTORY
        } else {
            flags
        };
        let file = File::from(
            unix::openat(parent, &name, flags, Mode::empty()).map_err(|_| unsafe_approval())?,
        );
        let metadata = file.metadata().map_err(|_| unsafe_approval())?;
        if directory {
            let owner = metadata.uid();
            let mode = metadata.mode();
            // Only root-owned sticky directories such as the system temp
            // directory can protect user-owned entries while allowing creation.
            if !metadata.is_dir()
                || (owner != 0 && owner != uid)
                || (mode & 0o022 != 0
                    && !(owner == 0 && mode & 0o1000 != 0
                        || azami_config::private_group_dir(&file, owner).is_some()))
            {
                return Err(unsafe_approval());
            }
            directories.push(file);
        } else {
            if !metadata.is_file()
                || metadata.uid() != uid
                || metadata.nlink() != 1
                || metadata.mode() & 0o022 != 0
            {
                return Err(unsafe_approval());
            }
            return Ok(Some(file));
        }
    }
    Err(unsafe_approval())
}

fn approval_path(paths: &Paths, xdg: Option<&Path>) -> Result<PathBuf, Error> {
    azami_config::user_config_path(xdg, Some(&paths.home)).ok_or(Error::ConfigurationInvalid)
}

fn service_config(paths: &Paths, xdg: Option<&Path>) -> Result<azami_cli::LocalConfig, Error> {
    let path = approval_path(paths, xdg)?;
    let user = match open_approval(&path, paths.uid)? {
        Some(mut file) => {
            let mut source = String::new();
            file.read_to_string(&mut source)
                .map_err(|_| Error::ConfigurationInvalid)?;
            azami_config::parse_user_config(&path, &source)
                .map_err(|_| Error::ConfigurationInvalid)?
        }
        None => None,
    };
    azami_cli::LocalConfig::with_user_config(user).map_err(|_| Error::ConfigurationInvalid)
}

fn approved_endpoint(
    approval: &azami_config::WorkerAdapterConfig,
    fallback: impl FnOnce() -> Result<Option<PathBuf>, Error>,
) -> Result<Option<PathBuf>, Error> {
    match (approval.enabled, &approval.socket) {
        (false, _) => Ok(None),
        (true, Some(path)) if path.is_absolute() => Ok(Some(path.clone())),
        (true, Some(_)) => Err(Error::ConfigurationInvalid),
        (true, None) => fallback()?.map(Some).ok_or(Error::ProviderUnavailable),
    }
}

fn configured_endpoint(
    paths: &Paths,
    xdg: Option<&Path>,
    explicit: Option<PathBuf>,
) -> Result<Option<PathBuf>, Error> {
    if explicit.is_some() {
        return Ok(explicit);
    }
    let Some(adapter) = crate::worker_service_adapter() else {
        return Ok(None);
    };
    adapter
        .endpoint(Some(&paths.home), xdg, false)
        .map(|endpoint| endpoint.map(|endpoint| endpoint.path))
        .map_err(|_| Error::ProviderUnavailable)
}

fn adapter_enabled(paths: &Paths, plan: &Plan) -> Result<bool, Error> {
    let xdg = plan.environment.get("XDG_CONFIG_HOME").map(Path::new);
    let local = service_config(paths, xdg)?;
    Ok(crate::composition::approved_terminal(&local, Some(&paths.home), xdg).is_some())
}

fn desired_plan(paths: &Paths, saved: &Plan) -> Result<Plan, Error> {
    approved_plan(paths, saved).map(|(plan, _)| plan)
}

fn approved_plan(paths: &Paths, saved: &Plan) -> Result<(Plan, bool), Error> {
    let xdg = saved.environment.get("XDG_CONFIG_HOME").map(Path::new);
    let local = service_config(paths, xdg)?;
    let Some(approval) = crate::composition::approved_terminal(&local, Some(&paths.home), xdg)
    else {
        if saved.provider_socket.is_none() {
            return Ok((saved.clone(), false));
        }
        let mut plan = saved.clone();
        set_adapter(&mut plan, None, "plugin")?;
        return Ok((plan, false));
    };
    let endpoint = approved_endpoint(approval, || {
        if saved.provider_socket.is_some() {
            return Ok(saved.provider_socket.clone());
        }
        let deployment = saved
            .config
            .as_deref()
            .map(load_worker_deployment)
            .transpose()
            .map_err(|_| Error::ConfigurationInvalid)?;
        let settings = resolve_worker(
            local.inputs(),
            &azami_config::Environment::capture(|_| None),
            &Invocation::default(),
            saved.config.as_deref().zip(deployment.as_ref()),
            None,
        )
        .map_err(|_| Error::ConfigurationInvalid)?;
        configured_endpoint(
            paths,
            xdg,
            settings
                .worker_provider_socket
                .map(|endpoint| endpoint.value),
        )
    })?;
    if endpoint == saved.provider_socket {
        return Ok((saved.clone(), approval.enabled));
    }
    let mut result = saved.clone();
    set_adapter(&mut result, endpoint, "plugin")?;
    Ok((result, approval.enabled))
}

async fn restart_with_approved_adapter(paths: &Paths, manager: &impl Manager) -> Result<(), Error> {
    match apply_adapter_on_restart(paths, manager).await {
        Err(Error::ProviderUnavailable) => {
            let pending = read_update(paths)?;
            let job = match &pending {
                Some(update) => validate_update(paths, manager, update)?.1,
                None => owned(paths, manager)?.1,
            };
            if job.as_ref().is_some_and(|job| job.pid.is_some()) {
                return Err(Error::ProviderUnavailable);
            }
            // Keep the approved settings pending while starting the saved Worker.
            if let Some(update) = pending {
                restore_update(paths, manager, &update).await?;
            }
            restart(paths, manager).await
        }
        result => result,
    }
}

async fn apply_adapter_on_restart(paths: &Paths, manager: &impl Manager) -> Result<(), Error> {
    let pending = read_update(paths)?;
    let next = if let Some(update) = pending {
        let (_, job) = validate_update(paths, manager, &update)?;
        let desired = desired_plan(paths, &update.previous.plan)?;
        if desired == update.next.plan {
            let running = job.as_ref().filter(|job| job.pid.is_some());
            if let Some(job) = running {
                let child = managed_child_status(&update.next.plan, Some(job)).await?;
                if adapter_settings(&desired, child.as_ref()) == AdapterSettings::Applied {
                    return Ok(());
                }
            }
            preflight_adapter_restart(paths, &desired).await?;
            return if running.is_some() {
                // The matching definition is already installed. Keep the update
                // record until the replacement child confirms its endpoint.
                restart(paths, manager).await.map_err(|error| match error {
                    Error::StartFailed => Error::AdapterStartFailed,
                    other => other,
                })
            } else {
                finish_update(paths, manager, update).await
            };
        }
        preflight_adapter_restart(paths, &desired).await?;
        restore_update(paths, manager, &update).await?;
        Some(desired)
    } else {
        None
    };
    let (saved, job) = owned(paths, manager)?;
    let saved = saved.ok_or(Error::ConfigurationInvalid)?;
    let desired = if let Some(next) = next {
        next
    } else {
        let desired = desired_plan(paths, &saved.plan)?;
        if desired != saved.plan {
            preflight_adapter_restart(paths, &desired).await?;
        }
        desired
    };
    if desired == saved.plan {
        // No manager action has intervened since the ownership check.
        return restart_owned(paths, manager, &saved, job).await;
    }
    if !paths.plist.exists() {
        return Err(Error::ConfigurationInvalid);
    }
    prepare_logs(paths)?;
    let receipt = checked_service_receipt_socket(&saved.plan, true)?;
    if job.as_ref().is_none_or(|job| job.pid.is_none()) && receipt_running(&receipt)? {
        return Err(Error::ForegroundWorker);
    }
    stop_for_restart(paths, manager, job.as_ref()).await?;
    if receipt_running(&receipt)? {
        return Err(Error::ForegroundWorker);
    }
    let next = Manifest {
        plist_sha256: digest(&plist(paths, &desired)?),
        plan: desired,
        ..saved.clone()
    };
    let update = AdapterUpdate {
        previous: saved,
        next,
        starting: false,
    };
    validate_update(paths, manager, &update)?;
    write_record(&paths.adapter_update(), &update)?;
    finish_update(paths, manager, update).await
}

async fn preflight_adapter_restart(paths: &Paths, plan: &Plan) -> Result<(), Error> {
    executable_entry(Some(&plan.executable), &plan.working_directory)?;
    verify_install_provider(paths, plan, true, None).await
}

async fn stop_for_restart(
    paths: &Paths,
    manager: &impl Manager,
    job: Option<&Job>,
) -> Result<(), Error> {
    restart_request::stop(
        &paths.state,
        paths.uid,
        job.and_then(|job| job.pid),
        async || match paths.platform {
            Platform::Linux if job.is_some() => systemd::stop(paths, manager).await,
            Platform::Linux => Ok(()),
            Platform::Mac => stop(paths, manager, STOP_BUDGET).await,
        },
    )
    .await
}

async fn restart(paths: &Paths, manager: &impl Manager) -> Result<(), Error> {
    if paths.platform == Platform::Linux {
        return systemd::restart(paths, manager).await;
    }
    let (saved, job) = owned(paths, manager)?;
    let saved = saved.ok_or(Error::ConfigurationInvalid)?;
    restart_owned(paths, manager, &saved, job).await
}

async fn restart_owned(
    paths: &Paths,
    manager: &impl Manager,
    saved: &Manifest,
    job: Option<Job>,
) -> Result<(), Error> {
    if paths.platform == Platform::Linux {
        return systemd::restart(paths, manager).await;
    }
    if !paths.plist.exists() {
        return Err(Error::ConfigurationInvalid);
    }
    executable_entry(Some(&saved.plan.executable), &saved.plan.working_directory)?;
    let socket = checked_service_receipt_socket(&saved.plan, true)?;
    if job.is_none() && receipt_running(&socket)? {
        return Err(Error::ForegroundWorker);
    }
    prepare_logs(paths)?;
    let pid = job.as_ref().and_then(|job| job.pid);
    restart_request::stop(&paths.state, paths.uid, pid, async || {
        stop_process(paths, manager, STOP_BUDGET, Some(saved)).await
    })
    .await?;
    if receipt_running(&socket)? {
        return Err(Error::ForegroundWorker);
    }
    // Launchctl actions target the label, so recheck ownership after stopping.
    let (current, job) = owned(paths, manager)?;
    if current.as_ref() != Some(saved) {
        return Err(Error::DefinitionConflict);
    }
    match job {
        Some(job) if job.pid.is_none() && job.state == "stopped" => {
            manager
                .action(&["kickstart".into(), paths.target()])
                .map_err(|_| Error::StartFailed)?;
            wait_started(paths, manager).await.map(|_| ())
        }
        Some(_) => Err(Error::ManagerUnavailable),
        None => start(paths, manager).await.map(|_| ()),
    }
}

async fn uninstall(paths: &Paths, manager: &impl Manager) -> Result<Vec<PathBuf>, Error> {
    if paths.platform == Platform::Linux {
        return systemd::uninstall(paths, manager).await;
    }
    if owned(paths, manager)?.0.is_none() {
        return Ok(Vec::new());
    }
    stop(paths, manager, STOP_BUDGET).await?;
    let mut retained = Vec::new();
    for original in [&paths.plist, &paths.manifest()] {
        match retain_file(paths, original) {
            Ok(Some(path)) => retained.push(path),
            Ok(None) => {}
            Err(error) if retained.is_empty() => return Err(error),
            Err(_) => {
                return Err(Error::RecoveryRequired {
                    path: paths.state.join("recovery").display().to_string(),
                });
            }
        }
    }
    if paths.plist.exists() || paths.manifest().exists() {
        return Err(Error::RecoveryRequired {
            path: paths.state.join("recovery").display().to_string(),
        });
    }
    Ok(retained)
}

fn absolute(path: &Path, cwd: &Path) -> Result<PathBuf, Error> {
    let path = if path.is_absolute() {
        path.to_owned()
    } else {
        cwd.join(path)
    };
    string(&path)?;
    Ok(path)
}

fn executable_available(path: &Path) -> bool {
    fs::metadata(path)
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

fn executable_entry(explicit: Option<&Path>, cwd: &Path) -> Result<PathBuf, Error> {
    let entry = explicit
        .map(Path::to_owned)
        .or_else(|| std::env::args_os().next().map(PathBuf::from))
        .ok_or(Error::ConfigurationInvalid)?;
    let entry = if entry.components().count() == 1 && !entry.is_absolute() {
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .map(|base| base.join(&entry))
            .find(|path| path.is_file())
            .ok_or(Error::ConfigurationInvalid)?
    } else {
        entry
    };
    let entry = absolute(&entry, cwd)?;
    if !executable_available(&entry) {
        return Err(Error::ConfigurationInvalid);
    }
    if explicit.is_none() && entry.components().any(|part| part.as_os_str() == "Cellar") {
        return Err(Error::ConfigurationInvalid);
    }
    if explicit.is_none()
        && fs::canonicalize(&entry).ok()
            != std::env::current_exe()
                .ok()
                .and_then(|path| fs::canonicalize(path).ok())
    {
        return Err(Error::ConfigurationInvalid);
    }
    Ok(entry)
}

pub(crate) const ADAPTER_DISABLED: &str = "AZAMI_MANAGED_WORKER_ADAPTER_DISABLED";

pub(crate) fn resolve_adapter(
    local: &azami_cli::LocalConfig,
    explicit: Option<&Path>,
    startup_override: bool,
    home: Option<&Path>,
    config: Option<&Path>,
    managed: bool,
) -> Result<Option<WorkerEndpoint>, Failure> {
    let Some(approved) = crate::composition::approved_terminal(local, home, config) else {
        return Ok(None);
    };
    let Some(adapter) = crate::worker_service_adapter() else {
        return Ok(None);
    };
    if managed && std::env::var_os(ADAPTER_DISABLED).as_deref() == Some(OsStr::new("1")) {
        return Ok(None);
    }
    if let Some(path) = explicit.filter(|_| startup_override) {
        return Ok(Some(WorkerEndpoint {
            path: path.to_owned(),
            source: WORKER_PROVIDER_SOCKET_ENV,
        }));
    }
    if !managed && let Some(path) = &approved.socket {
        if !path.is_absolute() {
            return Err(Failure::Service(Error::ConfigurationInvalid));
        }
        return Ok(Some(WorkerEndpoint {
            path: path.clone(),
            source: "plugin",
        }));
    }
    if let Some(path) = explicit {
        return Ok(Some(WorkerEndpoint {
            path: path.to_owned(),
            source: "worker.provider_socket",
        }));
    }
    adapter
        .endpoint(home, config, !managed)
        .map_err(|error| Failure::InvalidConfiguration {
            diagnostic: error.diagnostic,
        })
}

async fn verify_install_provider(
    paths: &Paths,
    plan: &Plan,
    saved: bool,
    invoking_target: Option<&str>,
) -> Result<(), Error> {
    let Some(socket) = plan.provider_socket.as_deref() else {
        return Ok(());
    };
    if !adapter_enabled(paths, plan)? {
        return Ok(());
    }
    let expected = invoking_target.filter(|_| !saved && plan.provider_source == "default");
    let adapter = crate::worker_service_adapter().ok_or(Error::ProviderUnavailable)?;
    match adapter.probe(socket, expected).await {
        Ok(true) => Ok(()),
        Ok(false) => Err(Error::ProviderTargetUnverified),
        Err(_) => Err(Error::ProviderUnavailable),
    }
}

async fn verify_install_adapter(paths: &Paths, plan: &mut Plan, saved: bool) -> Result<(), Error> {
    if plan.provider_socket.is_none() {
        return Ok(());
    }
    if !adapter_enabled(paths, plan)? {
        return set_adapter(plan, None, "plugin");
    }
    let target = crate::worker_service_adapter().and_then(|adapter| adapter.invoking_target());
    match verify_install_provider(paths, plan, saved, target.as_deref()).await {
        Err(Error::ProviderUnavailable) if !saved && plan.provider_source == "default" => {
            set_adapter(plan, None, "default")
        }
        result => result,
    }
}

fn set_adapter(plan: &mut Plan, endpoint: Option<PathBuf>, source: &str) -> Result<(), Error> {
    plan.environment.remove(WORKER_PROVIDER_SOCKET_ENV);
    plan.environment.remove(ADAPTER_DISABLED);
    if let Some(socket) = &endpoint {
        plan.environment
            .insert(WORKER_PROVIDER_SOCKET_ENV.into(), string(socket)?);
    } else {
        plan.environment.insert(ADAPTER_DISABLED.into(), "1".into());
    }
    plan.provider_socket = endpoint;
    plan.provider_source = source.into();
    Ok(())
}

const MINIMAL_PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";

fn service_path(value: Option<&OsStr>) -> Result<String, Error> {
    let entries = value
        .map(std::env::split_paths)
        .into_iter()
        .flatten()
        .filter(|path| path.is_absolute())
        .filter(|path| {
            path.to_str()
                .is_some_and(|s| !s.chars().any(char::is_control))
        })
        .collect::<Vec<_>>();
    std::env::join_paths(entries)
        .map_err(|_| Error::ConfigurationInvalid)?
        .into_string()
        .map_err(|_| Error::ConfigurationInvalid)
}

fn check_install_overrides(
    saved: &Plan,
    config: Option<&Path>,
    executable: Option<&Path>,
    working_directory: Option<&Path>,
) -> Result<(), Error> {
    if config.is_none() && executable.is_none() && working_directory.is_none() {
        return Ok(());
    }
    let cwd = std::env::current_dir().map_err(|_| Error::ConfigurationInvalid)?;
    if config
        .map(|path| absolute(path, &cwd))
        .transpose()?
        .as_ref()
        .is_some_and(|path| Some(path) != saved.config.as_ref())
        || executable
            .map(|path| {
                if path.components().count() == 1 && !path.is_absolute() {
                    executable_entry(Some(path), &cwd)
                } else {
                    absolute(path, &cwd)
                }
            })
            .transpose()?
            .as_ref()
            .is_some_and(|path| path != &saved.executable)
        || working_directory
            .map(|path| absolute(path, &cwd))
            .transpose()?
            .as_ref()
            .is_some_and(|path| path != &saved.working_directory)
    {
        return Err(Error::DefinitionConflict);
    }
    Ok(())
}

async fn service_codex(paths: &Paths, plan: &Plan) -> Option<PathBuf> {
    let mut environment = plan.environment.clone();
    environment.insert(
        "AZAMI_WORKER_SERVICE_STATE".into(),
        string(&paths.state).ok()?,
    );
    azami_worker::native_input::codex_executable_in_environment(
        &environment,
        &plan.working_directory,
        Instant::now() + Duration::from_secs(2),
    )
    .await
}

async fn plan(
    paths: &Paths,
    config: Option<&Path>,
    executable: Option<&Path>,
    working_directory: Option<&Path>,
    path: String,
    require_enrollment: bool,
) -> Result<Plan, Failure> {
    let cwd = std::env::current_dir().map_err(|_| Failure::Service(Error::ConfigurationInvalid))?;
    let xdg = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    let local = service_config(paths, xdg.as_deref()).map_err(Failure::Service)?;
    let approval = crate::composition::approved_terminal(&local, Some(&paths.home), xdg.as_deref());
    let config = config
        .map(|path| absolute(path, &cwd))
        .transpose()
        .map_err(Failure::Service)?;
    let deployment = config
        .as_deref()
        .map(load_worker_deployment)
        .transpose()
        .map_err(super::worker_config_failure)?;
    if deployment
        .as_ref()
        .is_some_and(|deployment| deployment.resolve().is_none())
    {
        return Err(Failure::Service(Error::ConfigurationInvalid));
    }
    let environment = azami_config::Environment::capture(|_| None);
    let invocation = Invocation::default();
    let mut settings = resolve_worker(
        local.inputs(),
        &environment,
        &invocation,
        config.as_deref().zip(deployment.as_ref()),
        None,
    )
    .map_err(super::worker_config_failure)?;
    let origin = super::worker_origin_path(xdg.as_deref(), Some(&paths.home))
        .ok_or(Failure::Service(Error::ConfigurationInvalid))?;
    super::apply_saved_worker_origin(&mut settings, Some(&origin))?;
    if require_enrollment {
        let origin = settings
            .server_url
            .as_ref()
            .ok_or(Failure::Service(Error::ConfigurationInvalid))?;
        // Validate existing enrollment without making any server connection.
        super::enrolled_worker_client(
            origin.value.as_str(),
            settings.non_replayable_unary_deadline_ms().get(),
        )?;
    }
    let provider = if let Some(approval) = approval {
        let socket = approved_endpoint(approval, || {
            configured_endpoint(
                paths,
                xdg.as_deref(),
                settings
                    .worker_provider_socket
                    .map(|endpoint| endpoint.value),
            )
        })
        .map_err(Failure::Service)?;
        socket.map(|path| WorkerEndpoint {
            path,
            source: "plugin",
        })
    } else {
        None
    };
    let mut environment = BTreeMap::from([
        (
            "HOME".into(),
            string(&paths.home).map_err(Failure::Service)?,
        ),
        ("PATH".into(), path),
    ]);
    for key in ["XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_RUNTIME_DIR"] {
        if let Some(value) = std::env::var_os(key) {
            let path = PathBuf::from(value);
            if !path.is_absolute() {
                return Err(Failure::Service(Error::ConfigurationInvalid));
            }
            environment.insert(key.into(), string(&path).map_err(Failure::Service)?);
        }
    }
    let working_directory =
        absolute(working_directory.unwrap_or(&paths.home), &cwd).map_err(Failure::Service)?;
    if !working_directory.is_dir() {
        return Err(Failure::Service(Error::ConfigurationInvalid));
    }
    let mut plan = Plan {
        executable: executable_entry(executable, &cwd).map_err(Failure::Service)?,
        config,
        working_directory,
        provider_socket: None,
        provider_source: String::new(),
        environment,
    };
    let (socket, source) = match provider {
        Some(provider) => (
            Some(absolute(&provider.path, &cwd).map_err(Failure::Service)?),
            provider.source,
        ),
        None => (
            None,
            if approval.is_some() {
                "plugin"
            } else {
                "default"
            },
        ),
    };
    set_adapter(&mut plan, socket, source).map_err(Failure::Service)?;
    if !require_enrollment {
        verify_install_adapter(paths, &mut plan, false)
            .await
            .map_err(Failure::Service)?;
    }
    Ok(plan)
}

#[derive(Serialize)]
pub(super) struct Status {
    component: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) install_outcome: Option<InstallOutcome>,
    path_updated: bool,
    manager: &'static str,
    installed: bool,
    pub(super) loaded: bool,
    enabled: Option<bool>,
    pub(super) readiness: &'static str,
    executable_entry: Option<PathBuf>,
    selected_build: Option<String>,
    running_build: Option<Build>,
    #[serde(skip_serializing_if = "Option::is_none")]
    delivery_build: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    managed: Option<crate::managed_worker::Status>,
    startup_mode: &'static str,
    boot_start: Option<bool>,
    login_required: Option<bool>,
    pub(super) state: String,
    pid: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    provider_availability: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    provider_observed_at_unix_ms: Option<u64>,
    adapter_settings: Option<AdapterSettings>,
    server_connection: &'static str,
    server_connection_log_events: [&'static str; 2],
    plan: Option<Plan>,
    codex_executable: Option<PathBuf>,
    codex_delivery: &'static str,
    minimal_service_path: bool,
    codex_repair_commands: Vec<String>,
    log_commands: Vec<String>,
    retained_files: Vec<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    linger_command: Option<String>,
    next_commands: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum AdapterSettings {
    Pending,
    Applied,
}

async fn managed_child_status(
    plan: &Plan,
    job: Option<&Job>,
) -> Result<Option<crate::managed_worker::Status>, Error> {
    let Some(pid) = job.and_then(|job| job.pid) else {
        return Ok(None);
    };
    let socket = saved_receipt_socket(plan)?;
    Ok(crate::managed_worker::status(&socket, pid).await)
}

fn adapter_settings(
    desired: &Plan,
    managed: Option<&crate::managed_worker::Status>,
) -> AdapterSettings {
    if managed
        .filter(|status| status.delivery_ready && status.delivery_pid.is_some())
        .and_then(|status| status.adapter.as_ref())
        .is_some_and(|runtime| runtime.endpoint == desired.provider_socket)
    {
        AdapterSettings::Applied
    } else {
        AdapterSettings::Pending
    }
}

async fn status(paths: &Paths, manager: &impl Manager) -> Result<Status, Error> {
    validate_paths(paths)?;
    if read_update(paths)?.is_some()
        && let Ok(operation) = lock(paths)
    {
        return status_locked(paths, manager, &operation, RegistrationView::Status).await;
    }
    describe_registration(paths, manager, RegistrationView::Status).await
}

#[derive(Clone, Copy)]
enum RegistrationView {
    Status,
    Action,
    Inspect,
}

async fn status_locked(
    paths: &Paths,
    manager: &impl Manager,
    _operation: &ExclusiveFileLock,
    view: RegistrationView,
) -> Result<Status, Error> {
    let status = describe_registration(paths, manager, view).await?;
    if status.adapter_settings == Some(AdapterSettings::Applied) && read_update(paths)?.is_some() {
        fs::remove_file(paths.adapter_update()).map_err(|_| Error::OperationFailed)?;
    }
    Ok(status)
}

async fn describe_registration(
    paths: &Paths,
    manager: &impl Manager,
    view: RegistrationView,
) -> Result<Status, Error> {
    validate_paths(paths)?;
    let update = read_update(paths)?;
    let (manifest, job) = if let Some(update) = &update {
        let (_, job) = validate_update(paths, manager, update)?;
        let manifest = if update.starting && job.as_ref().is_some_and(|job| job.pid.is_some()) {
            &update.next
        } else {
            &update.previous
        };
        (Some(manifest.clone()), job)
    } else {
        owned(paths, manager)?
    };
    describe_observed_registration(paths, manager, view, (manifest, job), update.as_ref()).await
}

async fn describe_started_registration(
    paths: &Paths,
    manager: &impl Manager,
    manifest: Manifest,
    job: Job,
) -> Result<Status, Error> {
    let is_current = |status: &Status| {
        status
            .pid
            .is_none_or(|pid| azami_plugin::unix_process::process_stamp(pid, paths.uid).is_some())
    };
    let status = describe_observed_registration(
        paths,
        manager,
        RegistrationView::Action,
        (Some(manifest), Some(job)),
        None,
    )
    .await?;
    if is_current(&status) {
        return Ok(status);
    }
    let status = describe_registration(paths, manager, RegistrationView::Action).await?;
    if is_current(&status) {
        Ok(status)
    } else {
        Err(Error::ManagerUnavailable)
    }
}

async fn describe_observed_registration(
    paths: &Paths,
    manager: &impl Manager,
    view: RegistrationView,
    (manifest, job): (Option<Manifest>, Option<Job>),
    update: Option<&AdapterUpdate>,
) -> Result<Status, Error> {
    let linger = if paths.platform == Platform::Linux {
        manager.linger(paths)?
    } else {
        None
    };
    let enabled = if manifest.is_some() && paths.plist.exists() {
        manager.enabled(paths)?
    } else {
        Some(false)
    };
    let mut plan = manifest.as_ref().map(Manifest::worker_plan);
    let codex_executable = match plan.as_ref() {
        Some(plan) => service_codex(paths, plan).await,
        None => None,
    };
    let codex_delivery = if manifest.is_none() {
        "not_installed"
    } else if codex_executable.is_some() {
        "available"
    } else {
        "unavailable"
    };
    let mut managed = if let Some(manifest) = &manifest {
        managed_child_status(&manifest.plan, job.as_ref()).await?
    } else {
        None
    };
    let (adapter_settings, adapter_enabled) = manifest.as_ref().map_or((None, false), |manifest| {
        let reference = update.map_or(&manifest.plan, |update| &update.previous.plan);
        let Ok((desired, enabled)) = approved_plan(paths, reference) else {
            return (Some(AdapterSettings::Pending), false);
        };
        let settings = if desired == manifest.plan {
            adapter_settings(&desired, managed.as_ref())
        } else {
            AdapterSettings::Pending
        };
        (Some(settings), enabled)
    });
    let endpoint = plan
        .as_ref()
        .and_then(|plan| plan.provider_socket.as_deref());
    let mut provider_observed_at_unix_ms = None;
    let provider_availability = match view {
        RegistrationView::Status if adapter_enabled => Some(match endpoint {
            None => "absent",
            Some(endpoint) if job.as_ref().and_then(|job| job.pid).is_some() => {
                match managed
                    .as_ref()
                    .and_then(|status| status.adapter_observation.as_ref())
                    .filter(|observation| observation.endpoint == endpoint)
                {
                    Some(observation) => {
                        provider_observed_at_unix_ms = Some(observation.observed_at_unix_ms);
                        if observation.available {
                            "available"
                        } else {
                            "unavailable"
                        }
                    }
                    None => "unknown",
                }
            }
            Some(endpoint) => match crate::worker_service_adapter() {
                Some(adapter) if adapter.responds(endpoint).await => "available",
                _ => "unavailable",
            },
        }),
        RegistrationView::Status => {
            if let Some(plan) = &mut plan {
                plan.provider_socket = None;
                plan.provider_source.clear();
                plan.environment.remove(WORKER_PROVIDER_SOCKET_ENV);
                plan.environment.remove(ADAPTER_DISABLED);
            }
            if let Some(managed) = &mut managed {
                managed.adapter = None;
                managed.adapter_observation = None;
            }
            None
        }
        RegistrationView::Action if plan.is_some() && endpoint.is_none() => Some("absent"),
        RegistrationView::Action | RegistrationView::Inspect => Some("unknown"),
    };
    let delivery_version = match view {
        RegistrationView::Status => managed
            .as_ref()
            .and_then(|status| status.delivery_build.as_deref())
            .filter(|build| identity_text(build))
            .map(str::to_owned),
        _ => job
            .as_ref()
            .and_then(|job| job.pid)
            .zip(managed.as_ref())
            .and_then(|(parent, managed)| delivery_build(paths, parent, managed)),
    };
    let selected_version = plan.as_ref().and_then(|plan| {
        if matches!(view, RegistrationView::Status)
            && let Some(stamp) = managed.as_ref().and_then(|status| status.selected_image)
            && Some(stamp) == crate::managed_worker::ImageStamp::read(&plan.executable)
        {
            return delivery_version.clone();
        }
        selected_build(plan)
    });
    if let Some(managed) = &mut managed {
        managed.adapter_observation = None;
        managed.delivery_build = None;
        managed.selected_image = None;
    }
    Ok(Status {
        component: "worker",
        install_outcome: None,
        path_updated: false,
        manager: if paths.platform == Platform::Linux {
            "systemd"
        } else {
            "launchd"
        },
        installed: manifest.is_some() && paths.plist.exists(),
        loaded: job.is_some(),
        enabled,
        readiness: "unknown",
        executable_entry: manifest
            .as_ref()
            .map(|manifest| manifest.plan.executable.clone()),
        selected_build: selected_version,
        running_build: job
            .as_ref()
            .and_then(|job| job.pid)
            .and_then(|pid| running_build(paths, pid)),
        delivery_build: delivery_version,
        managed,
        startup_mode: "login",
        boot_start: if paths.platform == Platform::Linux {
            linger.map(|linger| linger && manifest.is_some() && enabled == Some(true))
        } else {
            Some(false)
        },
        login_required: if paths.platform == Platform::Linux {
            linger.map(|linger| !linger)
        } else {
            Some(true)
        },
        state: job
            .as_ref()
            .map_or("not_loaded", |job| job.state.as_str())
            .into(),
        pid: job.and_then(|job| job.pid),
        provider_availability,
        provider_observed_at_unix_ms,
        adapter_settings,
        server_connection: "unknown",
        server_connection_log_events: ["worker_connection_lost", "worker_reconnected"],
        plan: plan.clone(),
        codex_delivery,
        codex_repair_commands: if manifest.is_some() && codex_executable.is_none() {
            vec!["azami node add SERVER".into()]
        } else {
            Vec::new()
        },
        codex_executable,
        minimal_service_path: plan.as_ref().is_some_and(|plan| {
            plan.environment
                .get("PATH")
                .is_some_and(|path| path == MINIMAL_PATH)
        }),
        log_commands: if paths.platform == Platform::Linux {
            vec![systemd::journal_command(paths)]
        } else {
            ["stderr", "startup"]
                .into_iter()
                .map(|stream| {
                    Ok(format!(
                        "tail -n 100 {}",
                        quote_shell_word(&string(&paths.log(stream))?)
                    ))
                })
                .collect::<Result<_, Error>>()?
        },
        retained_files: Vec::new(),
        linger_command: (paths.platform == Platform::Linux)
            .then(|| format!("loginctl enable-linger {}", paths.uid)),
        next_commands: if let Some(manifest) = &manifest {
            let mut commands = vec!["azami node show".into()];
            if executable_available(&manifest.plan.executable) {
                commands.push("azami worker restart".into());
            }
            commands
        } else {
            vec!["azami node add SERVER".into()]
        },
    })
}

#[derive(Debug, Deserialize, Serialize)]
struct Build {
    version: String,
    commit: String,
    source_state: String,
}

#[derive(Deserialize)]
struct Startup {
    event: String,
    role: String,
    pid: u32,
    started_at_unix_ms: u64,
    #[serde(flatten)]
    build: Build,
}

fn identity_text(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 256
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b" .()+-_;".contains(&byte))
}

fn selected_build(plan: &Plan) -> Option<String> {
    executable_build(
        &plan.executable,
        plan.environment.get("PATH").map_or("", String::as_str),
    )
}

fn delivery_build(
    paths: &Paths,
    parent: u32,
    managed: &crate::managed_worker::Status,
) -> Option<String> {
    if !managed.delivery_ready {
        return None;
    }
    let executable = delivery_executable(paths, parent, managed.delivery_pid?)?;
    executable_build(&executable, "")
}

fn delivery_executable(paths: &Paths, parent: u32, child: u32) -> Option<PathBuf> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

    let child = Pid::from_u32(child);
    let mut system = System::new().ok()?;
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[child]),
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::Always),
    );
    let process = system.process(child)?;
    let executable = process.exe()?;
    let directory = executable.parent()?;
    // The host pins a private copy for each child, even while the selected
    // executable is replaced. Probe only the running child in that directory.
    if process.parent() != Some(Pid::from_u32(parent))
        || executable.file_name()? != "azami"
        || directory.parent()? != paths.state.canonicalize().ok()?
        || !safe_path(directory, paths.uid, true, false).ok()?
        || !safe_path(executable, paths.uid, false, true).ok()?
    {
        return None;
    }
    Some(executable.to_owned())
}

fn executable_build(executable: &Path, path: &str) -> Option<String> {
    // --version is a parser-only operation. Do not pass enrollment or shell inputs.
    let output = tempfile::tempfile().ok()?;
    let mut child = Command::new(executable)
        .arg("--version")
        .env_clear()
        .env("PATH", path)
        .stdin(Stdio::null())
        .stdout(output.try_clone().ok()?)
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    if !wait_for_child(&mut child, Duration::from_secs(2))
        .ok()?
        .success()
    {
        return None;
    }
    use std::io::{Seek, SeekFrom};
    let mut output = output;
    output.seek(SeekFrom::Start(0)).ok()?;
    let mut text = String::new();
    output.take(1024).read_to_string(&mut text).ok()?;
    let text = text.trim();
    identity_text(text).then(|| text.to_owned())
}

fn startup_build(text: &str, pid: u32, process_start_seconds: u64) -> Option<Build> {
    text.lines()
        .rev()
        .filter_map(|line| serde_json::from_str::<Startup>(line).ok())
        .find(|record| {
            record.event == "build_identity"
                && record.role == "worker"
                && record.pid == pid
                && record.started_at_unix_ms / 1000 >= process_start_seconds
                && identity_text(&record.build.version)
                && identity_text(&record.build.commit)
                && identity_text(&record.build.source_state)
        })
        .map(|record| record.build)
}

fn running_build(paths: &Paths, pid: u32) -> Option<Build> {
    use std::io::{Seek, SeekFrom};
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
    let process_id = Pid::from_u32(pid);
    let mut system = System::new().ok()?;
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[process_id]),
        true,
        ProcessRefreshKind::nothing(),
    );
    let start = system.process(process_id)?.start_time();
    if start == 0 {
        return None;
    }
    if let Ok(Some(bytes)) = read_private(&paths.state.join("running-build.json"), paths.uid)
        && let Ok(text) = std::str::from_utf8(&bytes)
        && let Some(build) = startup_build(text, pid, start)
    {
        return Some(build);
    }
    let path = paths.log("stderr");
    if !safe_path(&path, paths.uid, false, true).ok()? {
        return None;
    }
    let mut log = OpenOptions::new()
        .read(true)
        .custom_flags(nix::libc::O_NOFOLLOW)
        .open(path)
        .ok()?;
    let offset = log.metadata().ok()?.len().saturating_sub(MAX_RECORD);
    log.seek(SeekFrom::Start(offset)).ok()?;
    let mut text = String::new();
    log.take(MAX_RECORD).read_to_string(&mut text).ok()?;
    startup_build(&text, pid, start)
}

fn write_identity(paths: &Paths, record: &str) -> Result<(), Error> {
    if record.len() >= 4096 {
        return Err(Error::ConfigurationInvalid);
    }
    let path = paths.state.join("running-build.json");
    if let Some(previous) = read_private(&path, paths.uid)? {
        let previous_record: Startup =
            serde_json::from_slice(&previous).map_err(|_| Error::DefinitionConflict)?;
        if previous_record.event != "build_identity" || previous_record.role != "worker" {
            return Err(Error::DefinitionConflict);
        }
    }
    // Written once before delivery. No queue or log-retention dependency.
    atomic_write(&path, record.as_bytes())
}

pub(super) async fn run(
    config: Option<&Path>,
    action: &WorkerAction,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    run_with_output(config, action, json, language, true).await
}

fn service_paths() -> Result<Paths, Failure> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|home| home.is_absolute())
        .ok_or(Failure::Service(Error::ConfigurationInvalid))?;
    let uid = nix::unistd::Uid::effective().as_raw();
    if uid == 0 {
        return Err(Failure::Service(Error::ConfigurationInvalid));
    }
    let fixture = fixture_manager::FixtureManager::new(&home).map_err(Failure::Service)?;
    let label = if fixture.is_some() {
        "org.azami.test.worker"
    } else {
        LABEL
    };
    let mut paths = Paths::new(home, uid, label.into());
    if fixture.is_some() && paths.platform == Platform::Linux {
        paths.label = "azami-worker-fixture.service".into();
        paths.plist.set_file_name(&paths.label);
    }
    Ok(paths)
}

pub(super) async fn inspect_setup_state(enrolled: bool) -> Result<(), Failure> {
    let paths = service_paths()?;
    let manager = systemd::NativeManager::new(&paths).map_err(Failure::Service)?;
    let path = service_path(std::env::var_os("PATH").as_deref()).map_err(Failure::Service)?;
    if path.is_empty() {
        return Err(Failure::Service(Error::WorkerPathEmpty));
    }
    // Without a saved plan, establish whether there is an endpoint to support
    // before probing the user's service manager.
    if !paths
        .manifest()
        .try_exists()
        .map_err(|_| Failure::Service(Error::DefinitionConflict))?
    {
        plan(&paths, None, None, None, path, false).await?;
        if !enrolled {
            return Ok(());
        }
    }
    let (saved, _) = owned(&paths, &manager).map_err(Failure::Service)?;
    match saved {
        Some(saved) if paths.plist.is_file() => {
            if !executable_available(&saved.plan.executable) {
                return Err(Failure::Service(Error::ExecutableUnavailable {
                    path: format!("{:?}", saved.plan.executable),
                }));
            }
            Ok(())
        }
        Some(saved) => {
            let desired = desired_plan(&paths, &saved.plan).map_err(Failure::Service)?;
            verify_install_provider(&paths, &desired, true, None)
                .await
                .map_err(Failure::Service)
        }
        None => Ok(()),
    }
}

pub(super) fn inspect_adapter_approval(
    path: &Path,
    plugin: &str,
    retry: &str,
) -> Result<(), Failure> {
    if crate::worker_service_adapter().is_some_and(|adapter| plugin == adapter.id())
        && let Ok(paths) = service_paths()
        && paths
            .manifest()
            .try_exists()
            .map_err(|_| Failure::Service(Error::DefinitionConflict))?
    {
        validate_paths(&paths).map_err(Failure::Service)?;
        if let Some(saved) = read_manifest(&paths).map_err(Failure::Service)? {
            if saved.schema != 1 || saved.label != paths.label {
                return Err(Failure::Service(Error::DefinitionConflict));
            }
            let xdg = saved.plan.environment.get("XDG_CONFIG_HOME");
            let expected = approval_path(&paths, xdg.map(Path::new)).map_err(Failure::Service)?;
            if path != expected {
                let next = match xdg.filter(|root| Path::new(root).is_absolute()) {
                    Some(root) => format!(
                        "XDG_CONFIG_HOME={} {retry}",
                        azami_cli::quote_shell_word(root)
                    ),
                    None => format!("env -u XDG_CONFIG_HOME {retry}"),
                };
                return Err(Failure::PluginWorkerConfigMismatch {
                    current: path.to_owned(),
                    expected,
                    next,
                });
            }
        }
    }
    let uid = rustix::process::geteuid().as_raw();
    open_approval(path, uid)
        .map(|_| ())
        .map_err(Failure::Service)
}

pub(super) struct PausedPluginWorker {
    _operation: ExclusiveFileLock,
    paths: Paths,
    restart: bool,
}

impl PausedPluginWorker {
    pub(super) async fn restart(self) -> Result<(), Error> {
        if self.restart {
            let manager = systemd::NativeManager::new(&self.paths)?;
            restart_with_approved_adapter(&self.paths, &manager).await?;
        }
        Ok(())
    }
}

pub(super) async fn stop_for_plugin_uninstall() -> Result<PausedPluginWorker, Failure> {
    let paths = service_paths()?;
    let manager = systemd::NativeManager::new(&paths).map_err(Failure::Service)?;
    let operation = lock(&paths).map_err(Failure::Service)?;
    let owns_service = paths
        .manifest()
        .try_exists()
        .map_err(|_| Failure::Service(Error::DefinitionConflict))?;
    let (saved, job) = if owns_service {
        owned(&paths, &manager).map_err(Failure::Service)?
    } else {
        (None, None)
    };
    let socket = match &saved {
        Some(saved) => checked_service_receipt_socket(&saved.plan, true),
        None => azami_worker::hook_receipts::socket_path().map_err(|_| Error::ConfigurationInvalid),
    }
    .map_err(Failure::Service)?;
    let restart = job.as_ref().is_some_and(|job| job.pid.is_some());
    if restart {
        stop_for_restart(&paths, &manager, job.as_ref())
            .await
            .map_err(Failure::Service)?;
    }
    if receipt_running(&socket).map_err(Failure::Service)? {
        return Err(Failure::Service(Error::ForegroundWorker));
    }
    Ok(PausedPluginWorker {
        _operation: operation,
        paths,
        restart,
    })
}

#[cfg(feature = "bundled-herdr")]
pub(super) async fn inspect() -> Result<Status, Failure> {
    let paths = service_paths()?;
    let manager = systemd::NativeManager::new(&paths).map_err(Failure::Service)?;
    describe_registration(&paths, &manager, RegistrationView::Status)
        .await
        .map_err(Failure::Service)
}

#[cfg(feature = "bundled-herdr")]
impl Status {
    pub(super) fn installed(&self) -> bool {
        self.installed
    }

    pub(super) fn running(&self) -> bool {
        self.pid.is_some()
    }

    pub(super) fn delivery_ready(&self) -> Option<bool> {
        self.managed.as_ref().map(|status| status.delivery_ready)
    }

    pub(super) fn login_start(&self) -> Option<bool> {
        self.enabled
    }

    pub(super) fn restart_after_failure(&self) -> Option<bool> {
        // A validated Azami login job has KeepAlive=false (launchd)
        // or Restart=no (systemd). A missing job has no login supervisor.
        self.installed.then_some(false)
    }

    pub(super) fn running_version(&self) -> Option<String> {
        self.delivery_build
            .as_deref()
            .and_then(short_build)
            .or_else(|| {
                let build = self.running_build.as_ref()?;
                Some(format!("{} ({})", build.version, build.commit.get(..8)?))
            })
    }

    pub(super) fn selected_version(&self) -> Option<String> {
        self.selected_build.as_deref().and_then(short_build)
    }

    pub(super) fn configured_display_name(&self) -> Result<Option<String>, Error> {
        let (config, xdg) = display_name_context(self.plan.as_ref());
        let deployment = config
            .as_deref()
            .map(load_worker_deployment)
            .transpose()
            .map_err(|_| Error::ConfigurationInvalid)?;
        let paths = service_paths().map_err(|_| Error::ConfigurationInvalid)?;
        azami_config::worker_display_name(deployment.as_ref(), xdg.as_deref(), Some(&paths.home))
            .map(|name| name.filter(|name| !name.is_empty()))
            .map_err(|_| Error::ConfigurationInvalid)
    }
}

fn display_name_context(plan: Option<&Plan>) -> (Option<PathBuf>, Option<PathBuf>) {
    match plan {
        Some(plan) => (
            plan.config.clone(),
            plan.environment.get("XDG_CONFIG_HOME").map(PathBuf::from),
        ),
        None => (None, std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from)),
    }
}

pub(super) fn setup_name_context() -> Result<(Option<PathBuf>, Option<PathBuf>, bool), Failure> {
    let paths = service_paths()?;
    let manager = systemd::NativeManager::new(&paths).map_err(Failure::Service)?;
    setup_name_context_for(&paths, &manager).map_err(Failure::Service)
}

fn setup_name_context_for(
    paths: &Paths,
    manager: &impl Manager,
) -> Result<(Option<PathBuf>, Option<PathBuf>, bool), Error> {
    let (saved, _) = inspect_owned(paths, manager, true)?;
    let (config, xdg) = display_name_context(saved.as_ref().map(|saved| &saved.plan));
    Ok((config, xdg, saved.is_some()))
}

#[cfg(feature = "bundled-herdr")]
fn short_build(version: &str) -> Option<String> {
    let (version, commit) = version.strip_prefix("azami ")?.split_once(" (commit ")?;
    Some(format!("{version} ({})", commit.get(..8)?))
}

pub(super) async fn setup_adapter_pending() -> bool {
    let Ok(paths) = service_paths() else {
        return false;
    };
    let Ok(manager) = systemd::NativeManager::new(&paths) else {
        return false;
    };
    describe_registration(&paths, &manager, RegistrationView::Inspect)
        .await
        .is_ok_and(|status| status.adapter_settings == Some(AdapterSettings::Pending))
}

pub(super) async fn setup_install() -> Result<Status, Failure> {
    let paths = service_paths()?;
    let manager = systemd::NativeManager::new(&paths).map_err(Failure::Service)?;
    let path = std::env::var_os("PATH");
    apply_action(
        &paths,
        &manager,
        None,
        &WorkerAction::Install {
            executable: None,
            working_directory: None,
        },
        None,
        path.as_deref(),
    )
    .await
}

pub(super) fn setup_definition() -> Option<PathBuf> {
    service_paths().ok().map(|paths| paths.plist)
}

pub(super) async fn run_with_output(
    config: Option<&Path>,
    action: &WorkerAction,
    json: bool,
    language: Language,
    write_result: bool,
) -> Result<(), Failure> {
    let paths = service_paths()?;
    let manager = systemd::NativeManager::new(&paths).map_err(Failure::Service)?;
    let path = std::env::var_os("PATH");
    let result = apply_action(
        &paths,
        &manager,
        config,
        action,
        write_result.then_some((json, language)),
        path.as_deref(),
    )
    .await?;
    if write_result {
        render_status(std::io::stdout().lock(), &result, json, language)
            .map_err(Failure::OutputFailed)?;
    }
    Ok(())
}

pub(crate) async fn remove_for_node() -> Result<Vec<PathBuf>, Failure> {
    let paths = service_paths()?;
    let manager = systemd::NativeManager::new(&paths).map_err(Failure::Service)?;
    let status = apply_action(&paths, &manager, None, &WorkerAction::Uninstall, None, None).await?;
    Ok(status.retained_files)
}

async fn apply_action(
    paths: &Paths,
    manager: &impl Manager,
    config: Option<&Path>,
    action: &WorkerAction,
    presentation: Option<(bool, Language)>,
    path: Option<&OsStr>,
) -> Result<Status, Failure> {
    if matches!(action, WorkerAction::Status) {
        return status(paths, manager).await.map_err(Failure::Service);
    }

    let operation = lock(paths).map_err(Failure::Service)?;
    if !matches!(action, WorkerAction::Restart)
        && read_update(paths).map_err(Failure::Service)?.is_some()
    {
        return Err(Failure::Service(Error::AdapterRestartRequired));
    }
    let mut retained_files = Vec::new();
    match action {
        WorkerAction::Install {
            executable,
            working_directory,
        } => {
            let (mut saved, job) = owned(paths, manager).map_err(Failure::Service)?;
            let path = service_path(path).map_err(Failure::Service)?;
            if path.is_empty() {
                return Err(Failure::Service(Error::WorkerPathEmpty));
            }
            let has_definition = paths.plist.exists();
            let mut path_update = None;
            let mut recovered_adapter = false;
            let mut plan = if let Some(saved) = &mut saved {
                check_install_overrides(
                    &saved.plan,
                    config,
                    executable.as_deref(),
                    working_directory.as_deref(),
                )
                .map_err(Failure::Service)?;
                if !executable_available(&saved.plan.executable) {
                    return Err(Failure::Service(Error::ExecutableUnavailable {
                        path: format!("{:?}", saved.plan.executable),
                    }));
                }
                if !has_definition && job.is_none() && saved.plan.provider_socket.is_some() {
                    let desired = desired_plan(paths, &saved.plan).map_err(Failure::Service)?;
                    if desired.provider_socket.is_none() {
                        saved.plan = desired;
                        saved.plist_sha256 =
                            digest(&plist(paths, &saved.plan).map_err(Failure::Service)?);
                        recovered_adapter = true;
                    }
                }
                let mut plan = saved.worker_plan();
                if plan.environment.get("PATH") != Some(&path) {
                    path_update = Some(path.clone());
                    plan.environment.insert("PATH".into(), path);
                }
                plan
            } else {
                plan(
                    paths,
                    config,
                    executable.as_deref(),
                    working_directory.as_deref(),
                    path,
                    true,
                )
                .await?
            };

            let needs_registration = saved.is_none() || !has_definition;
            // A complete owned registration can be intentionally stopped or unloaded.
            // Start only for initial or incomplete registration, never for convergence.
            if needs_registration {
                let socket = checked_service_receipt_socket(&plan, saved.is_some())
                    .map_err(Failure::Service)?;
                if job.is_none() && receipt_running(&socket).map_err(Failure::Service)? {
                    return Err(Failure::Service(Error::ForegroundWorker));
                }
                verify_install_adapter(paths, &mut plan, saved.is_some())
                    .await
                    .map_err(Failure::Service)?;
            }

            if let Some((json, language)) = presentation {
                let message = |key| azami_cli::service_message(language, key);
                if json {
                    let mut output = std::io::stderr().lock();
                    write_json(&mut output, &serde_json::json!({"service_plan": plan}))
                        .map_err(Failure::OutputFailed)?;
                } else {
                    eprintln!("{}", message("plan"));
                    eprintln!(
                        "  executable: {}
  {}: {} ({})
  working directory: {}
  config: {}",
                        plan.executable.display(),
                        message("adapter"),
                        plan.provider_socket.as_deref().map_or_else(
                            || message("adapter-no-endpoint"),
                            |path| path.display().to_string()
                        ),
                        plan.provider_source,
                        plan.working_directory.display(),
                        plan.config
                            .as_ref()
                            .map_or_else(|| "(default)".into(), |path| path.display().to_string())
                    );
                }
            }

            if needs_registration && let Some((json, language)) = presentation {
                let available = plan.provider_socket.is_some();
                if json {
                    write_json(
                        std::io::stderr().lock(),
                        &serde_json::json!({
                            "provider_verification": if available { "available" } else { "absent" },
                            "provider_source": plan.provider_source
                        }),
                    )
                    .map_err(Failure::OutputFailed)?;
                } else {
                    eprintln!(
                        "{} ({})",
                        azami_cli::service_message(
                            language,
                            if available {
                                "verified"
                            } else {
                                "adapter-absent"
                            }
                        ),
                        plan.provider_source
                    );
                }
            }
            if let Some(manifest) = saved.as_mut() {
                if let Some(path) = path_update {
                    save_worker_path(paths, manifest, path).map_err(Failure::Service)?;
                    if has_definition {
                        let mut result =
                            describe_registration(paths, manager, RegistrationView::Inspect)
                                .await
                                .map_err(Failure::Service)?;
                        result.path_updated = true;
                        return Ok(result);
                    }
                } else if recovered_adapter {
                    // Record the recovered plan first so a failed definition write can be retried.
                    write_record(&paths.manifest(), manifest).map_err(Failure::Service)?;
                }
            }
            if needs_registration {
                let definition_plan = saved.as_ref().map_or(&plan, |manifest| &manifest.plan);
                prepare_files(paths, definition_plan).map_err(Failure::Service)?;
                if let Some((manifest, job)) =
                    start(paths, manager).await.map_err(Failure::Service)?
                {
                    return describe_started_registration(paths, manager, manifest, job)
                        .await
                        .map_err(Failure::Service);
                }
            } else {
                let outcome = if let Some(pid) = job.as_ref().and_then(|job| job.pid) {
                    let socket =
                        checked_service_receipt_socket(&plan, true).map_err(Failure::Service)?;
                    crate::managed_worker::install(&socket, pid, &plan.executable)
                        .await
                        .map_err(|error| {
                            Failure::Service(match error {
                                crate::managed_worker::Error::Busy => Error::ActivationBusy,
                                crate::managed_worker::Error::TargetChanged => {
                                    Error::ActivationTargetChanged
                                }
                                crate::managed_worker::Error::RetirementRefused {
                                    reason,
                                    released,
                                } => Error::ActivationRetirementRefused { reason, released },
                                crate::managed_worker::Error::ReplacementWaiting => {
                                    Error::ActivationReplacementWaiting
                                }
                                crate::managed_worker::Error::ReplacementUnsupported => {
                                    Error::ActivationReplacementUnsupported
                                }
                                _ => Error::ActivationUncertain,
                            })
                        })?
                } else if job.as_ref().is_none_or(|job| job.state == "stopped") {
                    InstallOutcome::LeftStopped
                } else {
                    InstallOutcome::Unconfirmed
                };
                let mut result = describe_registration(paths, manager, RegistrationView::Inspect)
                    .await
                    .map_err(Failure::Service)?;
                result.install_outcome = Some(outcome);
                return Ok(result);
            }
        }
        WorkerAction::Stop => {
            if paths.platform == Platform::Linux {
                systemd::stop(paths, manager)
                    .await
                    .map_err(Failure::Service)?;
            } else {
                stop_process(paths, manager, STOP_BUDGET, None)
                    .await
                    .map_err(Failure::Service)?;
            }
        }
        WorkerAction::Restart => restart_with_approved_adapter(paths, manager)
            .await
            .map_err(Failure::Service)?,
        WorkerAction::Uninstall => {
            retained_files = uninstall(paths, manager).await.map_err(Failure::Service)?;
        }
        _ => return Err(Failure::InvalidArguments),
    }
    let mut result = status_locked(paths, manager, &operation, RegistrationView::Action)
        .await
        .map_err(Failure::Service)?;
    result.retained_files = retained_files;
    Ok(result)
}

fn render_status(
    mut output: impl Write,
    result: &Status,
    json: bool,
    language: Language,
) -> std::io::Result<()> {
    if json {
        return write_json(output, &SuccessReport { result });
    }
    let message = |key| azami_cli::service_message(language, key);
    if let Some(outcome) = result.install_outcome {
        writeln!(output, "{}", message(outcome.message()))?;
    }
    if result.path_updated {
        let guidance = if matches!(result.state.as_str(), "stopped" | "not_loaded" | "failed") {
            "path-next-start"
        } else {
            "path-restart"
        };
        writeln!(output, "{}", message(guidance))?;
    }
    if result.plan.is_some() {
        writeln!(
            output,
            "{}: {}",
            message("codex"),
            result
                .codex_executable
                .as_ref()
                .map_or_else(|| message("unknown"), |path| path.display().to_string())
        )?;
        writeln!(output, "{}", message("saved-path"))?;
        if result.codex_executable.is_none() {
            writeln!(output, "{}", message("codex-unavailable"))?;
        }
        if result.minimal_service_path {
            writeln!(output, "{}", message("minimal-path"))?;
        }
    }
    if let Some(settings) = result.adapter_settings {
        writeln!(
            output,
            "{}",
            message(match settings {
                AdapterSettings::Pending => "adapter-pending",
                AdapterSettings::Applied => "adapter-applied",
            })
        )?;
    }
    if let Some(command) = &result.linger_command {
        writeln!(output, "{}: {command}", message("linger"))?;
    }
    for path in &result.retained_files {
        writeln!(output, "{}: {}", message("retained"), path.display())?;
    }
    writeln!(
        output,
        "{}: {} (pid: {})",
        message("status"),
        result.state,
        result.pid.map_or_else(|| "-".into(), |pid| pid.to_string())
    )?;
    writeln!(
        output,
        "{}: {}; {}: {}",
        message("installed"),
        result.installed,
        message("enabled"),
        result
            .enabled
            .map_or_else(|| message("unknown"), |enabled| enabled.to_string())
    )?;
    writeln!(
        output,
        "{}: {}\n{}: {}",
        message("selected"),
        result
            .selected_build
            .as_deref()
            .unwrap_or(&message("unknown")),
        message("running"),
        result
            .delivery_build
            .as_deref()
            .unwrap_or(&message("unknown"))
    )?;
    if let Some(build) = &result.running_build {
        let display = if build.version.contains('-') {
            format!(
                "azami {} (commit {}; source {})",
                build.version, build.commit, build.source_state
            )
        } else {
            format!("azami {}", build.version)
        };
        if result.delivery_build.as_deref() != Some(display.as_str()) {
            writeln!(
                output,
                "{}: {} ({} {})",
                message("supervisor-build"),
                build.version,
                build.commit,
                build.source_state,
            )?;
        }
    }
    if let Some(plan) = &result.plan {
        writeln!(
            output,
            "{}: {}",
            message("executable"),
            plan.executable.display()
        )?;
    }
    if let Some(availability) = result.provider_availability {
        writeln!(
            output,
            "{}: {} ({availability})",
            message("adapter"),
            result
                .plan
                .as_ref()
                .and_then(|plan| plan.provider_socket.as_deref())
                .map_or_else(
                    || message("adapter-no-endpoint"),
                    |path| path.display().to_string()
                ),
        )?;
    }
    if let Some(observed_at) = result
        .provider_observed_at_unix_ms
        .and_then(|value| i64::try_from(value).ok())
        .and_then(azami_cli::format_unix_millis)
    {
        writeln!(
            output,
            "{}: {observed_at}",
            message("adapter-last-observed")
        )?;
    }
    writeln!(
        output,
        "{}",
        message(if !result.installed {
            "absent"
        } else if result.manager == "systemd" {
            "linux-login"
        } else {
            "login"
        })
    )?;
    if let Some(managed) = &result.managed {
        writeln!(
            output,
            "{}: {}",
            message("delivery-child"),
            managed
                .delivery_pid
                .map_or_else(|| "-".to_owned(), |pid| pid.to_string()),
        )?;
        if let Some(admission) = managed.admission {
            writeln!(output, "{}", message(admission.state.message()))?;
        }
        if managed.recovery_pending {
            writeln!(output, "{}", message("activation-pending"))?;
        }
        if managed.receipt_intake_fault {
            writeln!(output, "{}", message("receipt-intake-fault"))?;
        }
    }
    if result.provider_availability == Some("unavailable") {
        writeln!(output, "{}", message("provider-wait"))?;
    }
    if result.pid.is_some() {
        writeln!(output, "{}", message("connection-unknown"))?;
        writeln!(output, "{}", message("connection-log-evidence"))?;
    }
    writeln!(
        output,
        "{}: {}",
        message("logs"),
        result.log_commands.join("\n")
    )?;
    writeln!(
        output,
        "{}: {}",
        message("next"),
        result.next_commands.join("; ")
    )
}

#[cfg(all(test, target_os = "macos"))]
mod tests;

#[cfg(test)]
mod path_tests;

#[cfg(all(test, feature = "bundled-herdr"))]
mod adapter_tests;

#[cfg(all(test, feature = "bundled-herdr"))]
#[path = "../tests/support/herdr_registration.rs"]
mod herdr_registration;
#[cfg(all(test, target_os = "macos", feature = "bundled-herdr"))]
mod status_trial;
