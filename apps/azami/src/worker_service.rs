//! Owned Worker login services with shared installation and identity contracts.
//!
//! No manager output is forwarded: it can contain inherited environment values.
use std::{
    collections::BTreeMap,
    ffi::OsStr,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use azami_cli::{
    Failure, Language, ServiceFailure as Error, SuccessReport, WorkerCommand, quote_shell_word,
    write_json,
};
use azami_config::{
    Invocation, WORKER_PROVIDER_SOCKET_ENV, load_worker_deployment, resolve_worker,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::managed_worker::InstallOutcome;

#[cfg(target_os = "macos")]
pub(super) mod logging;
mod systemd;
#[cfg(target_os = "macos")]
pub(super) use logging::{save_identity, start_from_environment as managed_start};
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
    provider_socket: PathBuf,
    provider_source: String,
    environment: BTreeMap<String, String>,
}

#[derive(Deserialize, Serialize)]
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
        format!("gui/{}", self.uid)
    }
    fn manifest(&self) -> PathBuf {
        self.state.join("ownership.json")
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
    fn action(&self, args: &[String]) -> Result<(), Error>;
    fn linger(&self, _paths: &Paths) -> Result<Option<bool>, Error> {
        Ok(None)
    }
    fn enabled(&self, _paths: &Paths) -> Result<Option<bool>, Error> {
        Ok(None)
    }
}

struct Launchctl;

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
        let deadline = Instant::now() + budget;
        let status = loop {
            match child.try_wait().map_err(|_| Error::OperationFailed)? {
                Some(status) => break status,
                None if Instant::now() >= deadline => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(Error::ManagerUnavailable);
                }
                None => std::thread::sleep(Duration::from_millis(20)),
            }
        };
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
        let prefix = format!("\"{}\" => ", paths.label);
        Ok(Some(
            !text
                .lines()
                .map(str::trim)
                .any(|line| line.strip_prefix(&prefix) == Some("true")),
        ))
    }
    fn action(&self, args: &[String]) -> Result<(), Error> {
        if self.output(args)?.0 {
            Ok(())
        } else {
            Err(Error::OperationFailed)
        }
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
            if job.path.as_os_str().is_empty() {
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

fn safe_path(path: &Path, uid: u32, directory: bool, private: bool) -> Result<bool, Error> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(_) => return Err(Error::OperationFailed),
    };
    if metadata.file_type().is_symlink()
        || metadata.is_dir() != directory
        || (!directory && (!metadata.is_file() || metadata.nlink() != 1))
        || metadata.uid() != uid
    {
        return Err(Error::DefinitionConflict);
    }
    if metadata.mode() & if private { 0o077 } else { 0o022 } != 0 {
        return Err(if directory {
            let path = format!("{path:?}");
            if private {
                Error::DirectoryNotPrivate { path }
            } else {
                Error::DirectoryWritable { path }
            }
        } else {
            Error::DefinitionConflict
        });
    }
    Ok(true)
}

fn directory(path: &Path, uid: u32, private: bool) -> Result<(), Error> {
    if safe_path(path, uid, true, private)? {
        return Ok(());
    }
    let parent = path.parent().ok_or(Error::ConfigurationInvalid)?;
    directory(parent, uid, false)?;
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new()
        .mode(0o700)
        .create(path)
        .map_err(|_| Error::OperationFailed)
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

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    let mut file =
        tempfile::NamedTempFile::new_in(path.parent().ok_or(Error::ConfigurationInvalid)?)
            .map_err(|_| Error::OperationFailed)?;
    file.write_all(bytes)
        .and_then(|()| file.as_file().sync_all())
        .map_err(|_| Error::OperationFailed)?;
    file.persist(path).map_err(|_| Error::OperationFailed)?;
    Ok(())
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

struct OperationLock(File);

impl Drop for OperationLock {
    fn drop(&mut self) {
        // A child can briefly retain a duplicate descriptor before exec.
        let _ = self.0.unlock();
    }
}

fn lock(paths: &Paths) -> Result<OperationLock, Error> {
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
    file.try_lock().map_err(|_| Error::OperationFailed)?;
    Ok(OperationLock(file))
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
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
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
    validate_paths(paths)?;
    // Read-only status never creates files. Validate ancestors before opening.
    if paths.state.exists() {
        safe_path(&paths.state, paths.uid, true, true)?;
    }
    if let Some(parent) = paths.plist.parent() {
        safe_path(parent, paths.uid, true, false)?;
    }
    let manifest = read_private(&paths.manifest(), paths.uid)?
        .map(|bytes| {
            serde_json::from_slice::<Manifest>(&bytes).map_err(|_| Error::DefinitionConflict)
        })
        .transpose()?;
    if paths.platform == Platform::Linux {
        systemd::check_link_ownership(paths, manifest.is_some())?;
    }
    let saved = read_private(&paths.plist, paths.uid)?;
    let job = manager.inspect(paths)?;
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

pub(crate) fn managed_plan() -> Result<Option<crate::managed_worker::HostPlan>, Error> {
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
    load_host_plan(&paths).map(Some)
}

fn load_host_plan(paths: &Paths) -> Result<crate::managed_worker::HostPlan, Error> {
    let plan = systemd::validate_managed_start(paths)?.worker_plan();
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
) -> Result<(), Error> {
    let (_, job) = owned(paths, manager)?;
    let Some(job) = job else {
        return Ok(());
    };
    if job.pid.is_none() && job.state != "stopped" {
        return Err(Error::ManagerUnavailable);
    }
    if job.pid.is_some() {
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
            if Instant::now() >= deadline {
                return Err(Error::StopTimeout);
            }
            if observed.is_none_or(|job| job.pid.is_none()) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
    Ok(())
}

async fn stop(paths: &Paths, manager: &impl Manager, budget: Duration) -> Result<(), Error> {
    stop_process(paths, manager, budget).await?;
    if manager.inspect(paths)?.is_some() {
        manager.action(&["bootout".into(), paths.target()])?;
    }
    if manager.inspect(paths)?.is_some() {
        return Err(Error::OperationFailed);
    }
    Ok(())
}

async fn start(paths: &Paths, manager: &impl Manager) -> Result<(), Error> {
    if paths.platform == Platform::Linux {
        return systemd::start(paths, manager).await;
    }
    let (manifest, job) = owned(paths, manager)?;
    let manifest = manifest.ok_or(Error::ConfigurationInvalid)?;
    if job.is_some() {
        return Ok(());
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
    wait_started(paths, manager).await
}

async fn wait_started(paths: &Paths, manager: &impl Manager) -> Result<(), Error> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if owned(paths, manager)?
            .1
            .is_some_and(|job| job.pid.is_some())
        {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(Error::StartFailed);
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn restart(paths: &Paths, manager: &impl Manager) -> Result<(), Error> {
    if paths.platform == Platform::Linux {
        return systemd::restart(paths, manager).await;
    }
    let (saved, job) = owned(paths, manager)?;
    let saved = saved.ok_or(Error::ConfigurationInvalid)?;
    if !paths.plist.exists() {
        return Err(Error::ConfigurationInvalid);
    }
    executable_entry(Some(&saved.plan.executable), &saved.plan.working_directory)?;
    let socket = checked_service_receipt_socket(&saved.plan, true)?;
    if job.is_none() && receipt_running(&socket)? {
        return Err(Error::ForegroundWorker);
    }
    prepare_logs(paths)?;
    stop_process(paths, manager, STOP_BUDGET).await?;
    if receipt_running(&socket)? {
        return Err(Error::ForegroundWorker);
    }
    if manager.inspect(paths)?.is_some() {
        manager
            .action(&["kickstart".into(), paths.target()])
            .map_err(|_| Error::StartFailed)?;
        wait_started(paths, manager).await
    } else {
        start(paths, manager).await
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

async fn provider_available(path: &Path) -> bool {
    provider_snapshot(path).await.is_some()
}

async fn provider_snapshot(path: &Path) -> Option<azami_plugin::ObservationSnapshot> {
    use azami_plugin::{ProviderSettings, WorkerProvider};
    let provider = azami_plugin_herdr::HerdrWorkerProvider::new(path.to_owned());
    let host = provider
        .activate(ProviderSettings::new(
            std::num::NonZeroU64::new(5000).expect("nonzero"),
        ))
        .ok()?;
    host.observe()
        .await
        .ok()
        .map(|observation| observation.initial)
}

async fn verify_install_provider(
    plan: &Plan,
    saved: bool,
    invoking_pane: Option<&str>,
) -> Result<(), Error> {
    verify_provider(
        &plan.provider_socket,
        &plan.provider_source,
        saved,
        invoking_pane,
    )
    .await
}

async fn verify_provider(
    socket: &Path,
    source: &str,
    saved: bool,
    invoking_pane: Option<&str>,
) -> Result<(), Error> {
    let snapshot = provider_snapshot(socket)
        .await
        .ok_or(Error::ProviderUnavailable)?;
    if let Some(pane) =
        invoking_pane.filter(|pane| !saved && source == "default" && !pane.trim().is_empty())
        && !snapshot.panes.iter().any(|item| item.target.0 == pane)
    {
        return Err(Error::ProviderPaneUnverified);
    }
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
    let local = azami_cli::LocalConfig::load(xdg.as_deref(), Some(&paths.home))
        .map_err(super::worker_config_failure)?;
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
    let socket_env = std::env::var_os(WORKER_PROVIDER_SOCKET_ENV).map(PathBuf::from);
    let invocation = Invocation::default();
    let mut settings = resolve_worker(
        local.inputs(),
        &environment,
        &invocation,
        config.as_deref().zip(deployment.as_ref()),
        socket_env.as_deref(),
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
    let herdr_env = std::env::var_os("HERDR_SOCKET_PATH").filter(|value| !value.is_empty());
    let herdr_session = std::env::var_os("HERDR_SESSION");
    let provider_source: String = if socket_env
        .as_ref()
        .is_some_and(|path| !path.as_os_str().is_empty())
    {
        "AZAMI_WORKER_PROVIDER_SOCKET"
    } else if settings.worker_provider_socket.is_some() {
        "worker.provider_socket"
    } else if herdr_env.is_some() {
        "HERDR_SOCKET_PATH"
    } else if herdr_session.is_some() {
        "HERDR_SESSION"
    } else {
        "default"
    }
    .into();
    let explicit = settings
        .worker_provider_socket
        .as_ref()
        .map(|socket| socket.value.as_path())
        .or_else(|| herdr_env.as_deref().map(Path::new));
    let provider = azami_plugin_herdr::herdr_socket_path(
        explicit,
        herdr_session.as_deref(),
        xdg.as_deref(),
        Some(&paths.home),
    )
    .map_err(|error| Failure::InvalidConfiguration {
        diagnostic: error.to_string(),
    })?;
    let provider_socket = absolute(&provider, &cwd).map_err(Failure::Service)?;
    if !require_enrollment {
        let pane = std::env::var("HERDR_PANE_ID").ok();
        verify_provider(&provider_socket, &provider_source, false, pane.as_deref())
            .await
            .map_err(Failure::Service)?;
    }
    let mut environment = BTreeMap::from([
        (
            "HOME".into(),
            string(&paths.home).map_err(Failure::Service)?,
        ),
        ("PATH".into(), path),
        (
            WORKER_PROVIDER_SOCKET_ENV.into(),
            string(&provider_socket).map_err(Failure::Service)?,
        ),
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
    Ok(Plan {
        executable: executable_entry(executable, &cwd).map_err(Failure::Service)?,
        config,
        working_directory,
        provider_socket,
        provider_source,
        environment,
    })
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
    provider_availability: &'static str,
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

async fn status(paths: &Paths, manager: &impl Manager) -> Result<Status, Error> {
    describe_registration(paths, manager, true).await
}

async fn describe_registration(
    paths: &Paths,
    manager: &impl Manager,
    probe_provider: bool,
) -> Result<Status, Error> {
    let (manifest, job) = owned(paths, manager)?;
    let provider_availability = match manifest.as_ref().filter(|_| probe_provider) {
        Some(manifest) if provider_available(&manifest.plan.provider_socket).await => "available",
        Some(_) => "unavailable",
        None => "unknown",
    };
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
    let plan = manifest.as_ref().map(Manifest::worker_plan);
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
    let managed = match (manifest.as_ref(), job.as_ref().and_then(|job| job.pid)) {
        (Some(manifest), Some(pid)) => {
            let socket = saved_receipt_socket(&manifest.plan)?;
            crate::managed_worker::status(&socket, pid).await
        }
        _ => None,
    };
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
        selected_build: plan.as_ref().and_then(selected_build),
        running_build: job
            .as_ref()
            .and_then(|job| job.pid)
            .and_then(|pid| running_build(paths, pid)),
        delivery_build: job
            .as_ref()
            .and_then(|job| job.pid)
            .zip(managed.as_ref())
            .and_then(|(parent, managed)| delivery_build(paths, parent, managed)),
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
        server_connection: "unknown",
        server_connection_log_events: ["worker_connection_lost", "worker_reconnected"],
        plan: plan.clone(),
        codex_delivery,
        codex_repair_commands: if manifest.is_some() && codex_executable.is_none() {
            vec!["azami worker install".into()]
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
            let mut commands = vec!["azami worker status".into()];
            if executable_available(&manifest.plan.executable) {
                commands.push("azami worker restart".into());
            }
            commands
        } else {
            vec!["azami worker install".into()]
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
    let deadline = Instant::now() + Duration::from_secs(2);
    let success = loop {
        match child.try_wait().ok()? {
            Some(status) => break status.success(),
            None if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    };
    if !success {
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
    action: &WorkerCommand,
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
    Ok(Paths::new(home, uid, LABEL.into()))
}

pub(super) async fn inspect_setup_state() -> Result<(), Failure> {
    let paths = service_paths()?;
    let manager = systemd::NativeManager(paths.platform);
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
        Some(saved) => verify_install_provider(&saved.plan, true, None)
            .await
            .map_err(Failure::Service),
        None => Ok(()),
    }
}

pub(super) async fn setup_install(action: &WorkerCommand) -> Result<Status, Failure> {
    let paths = service_paths()?;
    let manager = systemd::NativeManager(paths.platform);
    let path = std::env::var_os("PATH");
    apply_action(&paths, &manager, None, action, None, path.as_deref()).await
}

pub(super) fn setup_definition() -> Option<PathBuf> {
    service_paths().ok().map(|paths| paths.plist)
}

pub(super) async fn run_with_output(
    config: Option<&Path>,
    action: &WorkerCommand,
    json: bool,
    language: Language,
    write_result: bool,
) -> Result<(), Failure> {
    let paths = service_paths()?;
    let manager = systemd::NativeManager(paths.platform);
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

async fn apply_action(
    paths: &Paths,
    manager: &impl Manager,
    config: Option<&Path>,
    action: &WorkerCommand,
    presentation: Option<(bool, Language)>,
    path: Option<&OsStr>,
) -> Result<Status, Failure> {
    if matches!(action, WorkerCommand::Status) {
        return status(paths, manager).await.map_err(Failure::Service);
    }

    let _lock = lock(paths).map_err(Failure::Service)?;
    let mut retained_files = Vec::new();
    match action {
        WorkerCommand::Install {
            executable,
            working_directory,
        } => {
            let (mut saved, job) = owned(paths, manager).map_err(Failure::Service)?;
            let path = service_path(path).map_err(Failure::Service)?;
            if path.is_empty() {
                return Err(Failure::Service(Error::WorkerPathEmpty));
            }
            let mut path_update = None;
            let plan = if let Some(saved) = &saved {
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
  Herdr: {} ({})
  working directory: {}
  config: {}",
                        plan.executable.display(),
                        plan.provider_socket.display(),
                        plan.provider_source,
                        plan.working_directory.display(),
                        plan.config
                            .as_ref()
                            .map_or_else(|| "(default)".into(), |path| path.display().to_string())
                    );
                }
            }

            let has_definition = paths.plist.exists();
            // A complete owned registration can be intentionally stopped or unloaded.
            // Start only for initial or incomplete registration, never for convergence.
            if saved.is_none() || !has_definition {
                let socket = checked_service_receipt_socket(&plan, saved.is_some())
                    .map_err(Failure::Service)?;
                if job.is_none() && receipt_running(&socket).map_err(Failure::Service)? {
                    return Err(Failure::Service(Error::ForegroundWorker));
                }
                let invoking_pane = std::env::var("HERDR_PANE_ID").ok();
                verify_install_provider(&plan, saved.is_some(), invoking_pane.as_deref())
                    .await
                    .map_err(Failure::Service)?;
                if let Some((json, language)) = presentation {
                    if json {
                        write_json(
                            std::io::stderr().lock(),
                            &serde_json::json!({
                                "provider_verification": "available",
                                "provider_source": plan.provider_source
                            }),
                        )
                        .map_err(Failure::OutputFailed)?;
                    } else {
                        eprintln!(
                            "{} ({})",
                            azami_cli::service_message(language, "verified"),
                            plan.provider_source
                        );
                    }
                }
            }
            if let Some((manifest, path)) = saved.as_mut().zip(path_update) {
                save_worker_path(paths, manifest, path).map_err(Failure::Service)?;
                if has_definition {
                    let mut result = describe_registration(paths, manager, false)
                        .await
                        .map_err(Failure::Service)?;
                    result.path_updated = true;
                    return Ok(result);
                }
            }
            if saved.is_none() || !has_definition {
                let definition_plan = saved.as_ref().map_or(&plan, |manifest| &manifest.plan);
                prepare_files(paths, definition_plan).map_err(Failure::Service)?;
                start(paths, manager).await.map_err(Failure::Service)?;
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
                let mut result = describe_registration(paths, manager, false)
                    .await
                    .map_err(Failure::Service)?;
                result.install_outcome = Some(outcome);
                return Ok(result);
            }
        }
        WorkerCommand::Restart => restart(paths, manager).await.map_err(Failure::Service)?,
        WorkerCommand::Uninstall => {
            retained_files = uninstall(paths, manager).await.map_err(Failure::Service)?;
        }
        _ => return Err(Failure::InvalidArguments),
    }
    let mut result = status(paths, manager).await.map_err(Failure::Service)?;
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
            "{}: {}\nHerdr: {} ({})",
            message("executable"),
            plan.executable.display(),
            plan.provider_socket.display(),
            result.provider_availability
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
    if result.provider_availability == "unavailable" {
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
