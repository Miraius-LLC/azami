//! Linux user services. Journal owns diagnostics; no process or log supervisor.
use super::*;
#[cfg(target_os = "linux")]
use std::sync::OnceLock;

pub(super) enum NativeManager {
    Native(Platform),
    Fixture(super::fixture_manager::FixtureManager),
}

impl NativeManager {
    pub(super) fn new(paths: &Paths) -> Result<Self, Error> {
        Ok(
            match super::fixture_manager::FixtureManager::new(&paths.home)? {
                Some(fixture) => Self::Fixture(fixture),
                None => Self::Native(paths.platform),
            },
        )
    }
}

impl Manager for NativeManager {
    fn inspect(&self, paths: &Paths) -> Result<Option<Job>, Error> {
        match self {
            Self::Native(Platform::Mac) => Launchctl.inspect(paths),
            Self::Native(Platform::Linux) => inspect(paths, &Systemctl),
            Self::Fixture(fixture) => fixture.inspect(paths),
        }
    }
    fn inspect_update(&self, paths: &Paths) -> Result<Option<Job>, Error> {
        match self {
            Self::Native(Platform::Mac) => Launchctl.inspect(paths),
            Self::Native(Platform::Linux) => inspect_unit(paths, &Systemctl, true),
            Self::Fixture(fixture) => fixture.inspect(paths),
        }
    }
    fn action(&self, args: &[String]) -> Result<(), Error> {
        match self {
            Self::Native(Platform::Mac) => Launchctl.action(args),
            Self::Native(Platform::Linux) => {
                if Systemctl.run(args)?.0 {
                    Ok(())
                } else {
                    Err(Error::OperationFailed)
                }
            }
            Self::Fixture(fixture) => fixture.action(args),
        }
    }
    fn linger(&self, paths: &Paths) -> Result<Option<bool>, Error> {
        if !matches!(self, Self::Native(Platform::Linux)) {
            return Ok(None);
        }
        let result = run_control(
            "/usr/bin/loginctl",
            &[
                "show-user".into(),
                paths.uid.to_string(),
                "--property=Linger".into(),
                "--value".into(),
                "--no-ask-password".into(),
            ],
        );
        Ok(match result {
            Ok((true, text)) if text.trim() == "yes" => Some(true),
            Ok((true, text)) if text.trim() == "no" => Some(false),
            _ => None,
        })
    }
    fn enabled(&self, paths: &Paths) -> Result<Option<bool>, Error> {
        match self {
            Self::Native(Platform::Mac) => Launchctl.enabled(paths),
            Self::Native(Platform::Linux) => link_exists(paths).map(Some),
            Self::Fixture(fixture) => fixture.enabled(paths),
        }
    }
}

trait Control {
    fn run(&self, args: &[String]) -> Result<(bool, String), Error>;
}
struct Systemctl;
impl Control for Systemctl {
    fn run(&self, args: &[String]) -> Result<(bool, String), Error> {
        run_control("/usr/bin/systemctl", &control_arguments(args))
    }
}
fn control_arguments(args: &[String]) -> Vec<String> {
    ["--user", "--no-pager", "--no-ask-password"]
        .into_iter()
        .map(String::from)
        .chain(args.iter().cloned())
        .collect()
}
fn run_control(program: &str, args: &[String]) -> Result<(bool, String), Error> {
    let output = tempfile::tempfile().map_err(|_| Error::OperationFailed)?;
    let mut child = Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(output.try_clone().map_err(|_| Error::OperationFailed)?)
        .spawn()
        .map_err(|_| Error::ManagerUnavailable)?;
    let deadline = Instant::now() + Duration::from_secs(35);
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|_| Error::OperationFailed)? {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::ManagerUnavailable);
        }
        std::thread::sleep(Duration::from_millis(20));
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
    Ok((status.success(), text))
}

fn inspect(paths: &Paths, control: &impl Control) -> Result<Option<Job>, Error> {
    inspect_unit(paths, control, false)
}

fn inspect_unit(
    paths: &Paths,
    control: &impl Control,
    recovering: bool,
) -> Result<Option<Job>, Error> {
    let (ok, text) = control.run(&[
        "show".into(),
        paths.label.clone(),
        "--property=LoadState,FragmentPath,DropInPaths,NeedDaemonReload,MainPID,ActiveState".into(),
    ])?;
    let values: BTreeMap<_, _> = text
        .lines()
        .filter_map(|line| line.split_once('='))
        .collect();
    if values.get("LoadState") == Some(&"not-found")
        && (ok
            || control
                .run(&["show".into(), "--property=Version".into()])?
                .0)
    {
        return Ok(None);
    }
    if !ok {
        return Err(Error::ManagerUnavailable);
    }
    if values.get("LoadState") != Some(&"loaded")
        || values.get("DropInPaths") != Some(&"")
        || values.get("FragmentPath").copied() != paths.plist.to_str()
    {
        return Err(Error::DefinitionConflict);
    }
    let manifest = read_private(&paths.manifest(), paths.uid)?.ok_or(Error::DefinitionConflict)?;
    let manifest: Manifest =
        serde_json::from_slice(&manifest).map_err(|_| Error::DefinitionConflict)?;
    let pid: u32 = values
        .get("MainPID")
        .ok_or(Error::DefinitionConflict)?
        .parse()
        .map_err(|_| Error::DefinitionConflict)?;
    let state = match values.get("ActiveState").copied() {
        Some("active") => "running",
        Some("inactive") => "stopped",
        Some("failed") => "failed",
        Some("activating" | "deactivating") => "transitioning",
        _ => "unknown",
    };
    let safe_reload = recovering && pid == 0 && matches!(state, "stopped" | "failed");
    match values.get("NeedDaemonReload").copied() {
        Some("no") => {}
        Some("yes") if safe_reload => {}
        _ => return Err(Error::DefinitionConflict),
    }
    Ok(Some(Job {
        path: paths.plist.clone(),
        arguments: arguments(paths, &manifest.plan)?,
        pid: (pid != 0).then_some(pid),
        state: state.into(),
    }))
}

fn exec_argument(value: &str) -> Result<String, Error> {
    if value.chars().any(char::is_control) {
        return Err(Error::ConfigurationInvalid);
    }
    Ok(format!(
        "\"{}\"",
        value
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('%', "%%")
            .replace('$', "$$")
    ))
}

fn directory_value(path: &Path) -> Result<String, Error> {
    // config_parse_working_directory expands specifiers but does not unquote
    // or C-unescape its value. Preserve literal quotes, dollars and backslashes.
    let mut value = string(path)?.replace('%', "%%");
    if !path.is_absolute() {
        return Err(Error::ConfigurationInvalid);
    }
    // Avoid config-line trimming or continuation for a directory ending in a
    // space or backslash. The suffix names the same directory.
    if value.ends_with(' ') || value.ends_with('\\') {
        value.push_str("/.");
    }
    Ok(value)
}

pub(super) fn unit(paths: &Paths, plan: &Plan) -> Result<Vec<u8>, Error> {
    let args = arguments(paths, plan)?
        .iter()
        .map(|arg| exec_argument(arg))
        .collect::<Result<Vec<_>, _>>()?
        .join(" ");
    Ok(format!("[Unit]\nDescription=Azami Worker\n\n[Service]\nType=exec\nExecStart={args}\nWorkingDirectory={}\nUMask=0077\nRestart=no\nKillSignal=SIGTERM\nKillMode=control-group\nTimeoutStopSec=30\nSendSIGKILL=no\nStandardOutput=journal\nStandardError=journal\n\n[Install]\nWantedBy=default.target\n", directory_value(&plan.working_directory)?).into_bytes())
}

fn link(paths: &Paths) -> PathBuf {
    paths
        .plist
        .parent()
        .expect("unit has parent")
        .join("default.target.wants")
        .join(&paths.label)
}
fn link_exists(paths: &Paths) -> Result<bool, Error> {
    let link = link(paths);
    safe_path(
        link.parent().ok_or(Error::ConfigurationInvalid)?,
        paths.uid,
        true,
        false,
    )?;
    match fs::symlink_metadata(&link) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(Error::OperationFailed),
        Ok(metadata)
            if metadata.file_type().is_symlink()
                && metadata.uid() == paths.uid
                && fs::read_link(link).ok().as_ref() == Some(&paths.plist) =>
        {
            Ok(true)
        }
        Ok(_) => Err(Error::DefinitionConflict),
    }
}
pub(super) fn check_link_ownership(paths: &Paths, has_manifest: bool) -> Result<(), Error> {
    if link_exists(paths)? && !has_manifest {
        return Err(Error::DefinitionConflict);
    }
    Ok(())
}
fn enable(paths: &Paths) -> Result<(), Error> {
    if link_exists(paths)? {
        return Ok(());
    }
    let link = link(paths);
    directory(
        link.parent().ok_or(Error::ConfigurationInvalid)?,
        paths.uid,
        false,
    )?;
    std::os::unix::fs::symlink(&paths.plist, link).map_err(|_| Error::DefinitionConflict)
}

pub(super) async fn start(paths: &Paths, manager: &impl Manager) -> Result<(), Error> {
    let (manifest, job) = owned(paths, manager)?;
    let manifest = manifest.ok_or(Error::ConfigurationInvalid)?;
    if job.is_some() && link_exists(paths)? {
        return Ok(());
    }
    if receipt_running(&checked_service_receipt_socket(&manifest.plan, true)?)? {
        return Err(Error::ForegroundWorker);
    }
    enable(paths)?;
    manager.action(&["daemon-reload".into()])?;
    owned(paths, manager)?;
    manager
        .action(&["start".into(), paths.label.clone()])
        .map_err(|_| Error::StartFailed)?;
    wait_started(paths, manager).await.map(|_| ())
}
pub(super) async fn stop(paths: &Paths, manager: &impl Manager) -> Result<(), Error> {
    owned(paths, manager)?;
    // --no-block avoids waiting for the stop job inside systemctl. The poll
    // window is checked between observations; each manager call has its own
    // 35-second bound, so this is not a 30-second whole-operation deadline.
    // SendSIGKILL=no in the verified unit also protects manager-driven stops.
    manager.action(&["stop".into(), "--no-block".into(), paths.label.clone()])?;
    let deadline = tokio::time::Instant::now() + STOP_BUDGET;
    let mut reset = false;
    loop {
        let observed = owned(paths, manager)?.1;
        if tokio::time::Instant::now() >= deadline {
            return Err(Error::StopTimeout);
        }
        if !reset && matches!(&observed, Some(job) if job.pid.is_none() && job.state == "failed") {
            manager.action(&["reset-failed".into(), paths.label.clone()])?;
            reset = true;
        }
        if observed.is_none_or(|job| job.pid.is_none() && job.state == "stopped") {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}
pub(super) async fn restart(paths: &Paths, manager: &impl Manager) -> Result<(), Error> {
    let (manifest, job) = owned(paths, manager)?;
    let manifest = manifest.ok_or(Error::ConfigurationInvalid)?;
    executable_entry(
        Some(&manifest.plan.executable),
        &manifest.plan.working_directory,
    )?;
    let socket = checked_service_receipt_socket(&manifest.plan, true)?;
    if job.as_ref().is_none_or(|job| job.pid.is_none()) && receipt_running(&socket)? {
        return Err(Error::ForegroundWorker);
    }
    super::stop_for_restart(paths, manager, job.as_ref()).await?;
    if receipt_running(&socket)? {
        return Err(Error::ForegroundWorker);
    }
    reload_updated_definition(paths, manager)?;
    start_updated(paths, manager).await
}

pub(super) fn reload_updated_definition(
    paths: &Paths,
    manager: &impl Manager,
) -> Result<(), Error> {
    enable(paths)?;
    manager.action(&["daemon-reload".into()])?;
    Ok(())
}

pub(super) async fn start_updated(paths: &Paths, manager: &impl Manager) -> Result<(), Error> {
    owned(paths, manager)?;
    manager.action(&["reset-failed".into(), paths.label.clone()])?;
    manager
        .action(&["start".into(), paths.label.clone()])
        .map_err(|_| Error::StartFailed)?;
    wait_started(paths, manager).await.map(|_| ())
}
pub(super) async fn uninstall(
    paths: &Paths,
    manager: &impl Manager,
) -> Result<Vec<PathBuf>, Error> {
    let (manifest, job) = owned(paths, manager)?;
    if manifest.is_none() {
        if link_exists(paths)? {
            return Err(Error::DefinitionConflict);
        }
        return Ok(Vec::new());
    }
    link_exists(paths)?;
    if job.is_some() {
        stop(paths, manager).await?;
    }
    let mut retained = Vec::new();
    let result = (|| {
        for original in [link(paths), paths.plist.clone()] {
            if let Some(path) = retain_file(paths, &original)? {
                retained.push(path);
            }
        }
        manager.action(&["daemon-reload".into()])?;
        // Retain the manifest if the manager still has a cached registration.
        // A later explicit retry can finish after it has unloaded.
        if paths.plist.exists() || link_exists(paths)? {
            return Err(Error::DefinitionConflict);
        }
        if manager.inspect(paths)?.is_some() {
            return Err(Error::DefinitionConflict);
        }
        if let Some(path) = retain_file(paths, &paths.manifest())? {
            retained.push(path);
        }
        Ok(())
    })();
    result.map_err(|error| {
        if retained.is_empty() {
            error
        } else {
            Error::RecoveryRequired {
                path: paths.state.join("recovery").display().to_string(),
            }
        }
    })?;
    Ok(retained)
}

pub(super) fn journal_command(paths: &Paths) -> String {
    format!(
        "journalctl --user --unit={} -n 100 --no-pager",
        quote_shell_word(&paths.label)
    )
}

// Startup identity needs verified files, not another user-bus connection.
// Status independently obtains the actual manager PID before trusting the record.
pub(super) fn validate_managed_start(paths: &Paths) -> Result<Manifest, Error> {
    struct FilesOnly;
    impl Manager for FilesOnly {
        fn inspect(&self, _: &Paths) -> Result<Option<Job>, Error> {
            Ok(None)
        }
        fn action(&self, _: &[String]) -> Result<(), Error> {
            Err(Error::OperationFailed)
        }
    }
    let update = read_update(paths)?;
    if update.as_ref().is_some_and(|update| !update.starting) {
        return Err(Error::AdapterRestartRequired);
    }
    let manifest = owned(paths, &FilesOnly)?
        .0
        .filter(|_| paths.plist.exists())
        .ok_or(Error::DefinitionConflict)?;
    if update
        .as_ref()
        .is_some_and(|update| manifest != update.next)
    {
        return Err(Error::AdapterRestartRequired);
    }
    Ok(manifest)
}

#[cfg(target_os = "linux")]
static MANAGED: OnceLock<Paths> = OnceLock::new();
#[cfg(target_os = "linux")]
pub(crate) fn managed_start() -> Result<Option<()>, Error> {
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
    validate_managed_start(&paths)?;
    MANAGED.set(paths).map_err(|_| Error::OperationFailed)?;
    Ok(Some(()))
}
#[cfg(target_os = "linux")]
pub(crate) fn save_identity(record: &str) {
    if let Some(paths) = MANAGED.get()
        && let Err(error) = super::write_identity(paths, record)
    {
        eprintln!("Worker startup identity was not saved: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    fn fixture() -> (tempfile::TempDir, Paths, Plan) {
        // The saved runtime directory needs to fit a Unix receipt socket path.
        let temp = tempfile::Builder::new()
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir_in("/tmp")
            .unwrap();
        let home = fs::canonicalize(temp.path()).unwrap();
        let paths = Paths::linux(home.clone(), nix::unistd::Uid::effective().as_raw());
        let plan = Plan {
            executable: "/bin/sh".into(),
            config: None,
            working_directory: home.clone(),
            provider_socket: Some(home.join("herdr.sock")),
            provider_source: "default".into(),
            interactive: false,
            environment: BTreeMap::from([
                ("HOME".into(), string(&home).unwrap()),
                (
                    "XDG_RUNTIME_DIR".into(),
                    string(&home.join("runtime")).unwrap(),
                ),
            ]),
        };
        (temp, paths, plan)
    }

    #[derive(Default)]
    struct Fake {
        job: RefCell<Option<Job>>,
        actions: RefCell<Vec<Vec<String>>>,
        fail_start: Cell<bool>,
        stubborn: Cell<bool>,
    }
    impl Manager for Fake {
        fn inspect(&self, _: &Paths) -> Result<Option<Job>, Error> {
            Ok(self.job.borrow().clone())
        }
        fn action(&self, args: &[String]) -> Result<(), Error> {
            self.actions.borrow_mut().push(args.to_vec());
            match args[0].as_str() {
                "daemon-reload"
                    if self
                        .job
                        .borrow()
                        .as_ref()
                        .is_some_and(|job| !job.path.exists()) =>
                {
                    *self.job.borrow_mut() = None;
                }
                "start" if self.fail_start.get() => return Err(Error::OperationFailed),
                "start" => self.job.borrow_mut().as_mut().unwrap().pid = Some(123),
                "stop" if !self.stubborn.get() => {
                    if let Some(job) = self.job.borrow_mut().as_mut() {
                        job.pid = None;
                        job.state = "stopped".into();
                    }
                }
                "reset-failed" => {
                    if let Some(job) = self.job.borrow_mut().as_mut()
                        && job.state == "failed"
                        && job.pid.is_none()
                    {
                        job.state = "stopped".into();
                    }
                }
                _ => {}
            }
            Ok(())
        }
        fn linger(&self, _: &Paths) -> Result<Option<bool>, Error> {
            Ok(Some(false))
        }
        fn enabled(&self, paths: &Paths) -> Result<Option<bool>, Error> {
            link_exists(paths).map(Some)
        }
    }
    fn loaded(paths: &Paths, plan: &Plan) -> Fake {
        Fake {
            job: RefCell::new(Some(Job {
                path: paths.plist.clone(),
                arguments: arguments(paths, plan).unwrap(),
                state: "stopped".into(),
                pid: None,
            })),
            ..Fake::default()
        }
    }

    #[tokio::test]
    async fn systemd_refuses_an_overlong_saved_receipt_socket_before_manager_actions() {
        let (_temp, paths, mut plan) = fixture();
        let runtime = paths.home.join("r".repeat(160));
        plan.environment
            .insert("XDG_RUNTIME_DIR".into(), string(&runtime).unwrap());
        let _lock = lock(&paths).unwrap();
        prepare_files(&paths, &plan).unwrap();
        let manager = Fake::default();

        let start_error = Failure::Service(start(&paths, &manager).await.unwrap_err());
        let running = loaded(&paths, &plan);
        {
            let mut job = running.job.borrow_mut();
            let job = job.as_mut().unwrap();
            job.pid = Some(123);
            job.state = "running".into();
        }
        let restart_error = Failure::Service(restart(&paths, &running).await.unwrap_err());
        for failure in [start_error, restart_error] {
            let report = failure.report();
            assert_eq!(report.code, "worker_receipt_socket_path_too_long");
            assert_eq!(report.exit_code, 78);
            assert!(report.message.contains(runtime.to_str().unwrap()));
            assert!(report.message.contains("saved Worker service"));
            assert!(report.message.contains("leaves the saved setting in place"));
            assert!(report.message.contains("shorter XDG_RUNTIME_DIR"));
            assert!(report.message.contains("azami node delete"));
            assert!(report.message.contains("azami node add SERVER"));
            let japanese = failure.terminal_report(Language::Japanese);
            assert!(japanese.message.contains("保存済み設定はそのまま"));
            assert!(japanese.message.contains("azami node delete"));
            assert!(japanese.message.contains("azami node add SERVER"));
        }
        assert!(manager.actions.borrow().is_empty());
        assert!(running.actions.borrow().is_empty());
        assert_eq!(running.job.borrow().as_ref().unwrap().pid, Some(123));
        let observed = status(&paths, &running).await.unwrap();
        assert!(observed.installed && observed.loaded);
        assert_eq!(observed.state, "running");
        assert_eq!(observed.pid, Some(123));
        assert!(observed.managed.is_none());
        assert!(observed.log_commands[0].starts_with("journalctl --user"));
        assert!(!runtime.exists());
    }

    #[tokio::test]
    async fn legacy_unit_requires_previous_binary_without_changing_registration() {
        let (_temp, paths, mut plan) = fixture();
        plan.config = Some(paths.home.join("worker.toml"));
        let _lock = lock(&paths).unwrap();
        prepare_files(&paths, &plan).unwrap();
        let current = fs::read_to_string(&paths.plist).unwrap();
        assert!(current.contains("\"worker\" \"start\" \"--config\""));
        let legacy = current.replace("\"worker\" \"start\"", "\"worker\"");
        fs::write(&paths.plist, &legacy).unwrap();
        let mut manifest: Manifest =
            serde_json::from_slice(&fs::read(paths.manifest()).unwrap()).unwrap();
        manifest.plist_sha256 = digest(legacy.as_bytes());
        let record = serde_json::to_vec(&manifest).unwrap();
        fs::write(paths.manifest(), &record).unwrap();
        let manager = Fake::default();
        assert!(matches!(
            status(&paths, &manager).await,
            Err(Error::DefinitionConflict)
        ));
        for language in [Language::English, Language::Japanese] {
            let report = Failure::Service(Error::DefinitionConflict).terminal_report(language);
            assert!(report.message.contains("azami node delete"));
            assert!(report.message.contains("azami node add SERVER"));
        }
        assert_eq!(fs::read_to_string(&paths.plist).unwrap(), legacy);
        assert_eq!(fs::read(paths.manifest()).unwrap(), record);
        assert!(manager.actions.borrow().is_empty());
    }

    #[test]
    fn startup_identity_is_private_independent_of_journal_and_requires_owned_files() {
        let (_temp, paths, plan) = fixture();
        let _lock = lock(&paths).unwrap();
        assert!(validate_managed_start(&paths).is_err());
        prepare_files(&paths, &plan).unwrap();
        validate_managed_start(&paths).unwrap();
        let record = r#"{"event":"build_identity","role":"worker","pid":42,"started_at_unix_ms":1000,"version":"0.0.3-dev","commit":"old","source_state":"clean"}"#;
        write_identity(&paths, record).unwrap();
        let record = record.replace("old", "new").replace("1000", "3000");
        write_identity(&paths, &record).unwrap();
        let saved = fs::read_to_string(paths.state.join("running-build.json")).unwrap();
        assert_eq!(startup_build(&saved, 42, 2).unwrap().commit, "new");
        assert!(startup_build(&saved, 43, 2).is_none());
        assert!(startup_build(&saved, 42, 4).is_none());
        assert!(!paths.log("stderr").exists());
        fs::write(&paths.plist, b"independent edit").unwrap();
        assert!(matches!(
            validate_managed_start(&paths),
            Err(Error::DefinitionConflict)
        ));
    }

    #[test]
    fn directory_fields_preserve_literal_path_characters() {
        let path = Path::new("/tmp/a space/%n/$HOME/quoted\"back\\slash");
        assert_eq!(
            directory_value(path).unwrap(),
            "/tmp/a space/%%n/$HOME/quoted\"back\\slash"
        );
        assert_eq!(
            directory_value(Path::new("/tmp/end\\")).unwrap(),
            "/tmp/end\\/."
        );
        assert_eq!(
            directory_value(Path::new("/tmp/end ")).unwrap(),
            "/tmp/end /."
        );
        assert!(directory_value(Path::new("relative")).is_err());
        assert!(directory_value(Path::new("/tmp/line\nbreak")).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn generated_units_pass_systemd_analyze_verify() {
        // Verification only: no user bus, registration or service start.
        let version = match Command::new("systemd-analyze").arg("--version").output() {
            Ok(output) => output,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                eprintln!(
                    "SKIP generated_units_pass_systemd_analyze_verify: systemd-analyze is not installed"
                );
                return;
            }
            Err(error) => panic!("cannot invoke systemd-analyze: {error}"),
        };
        assert!(version.status.success(), "systemd-analyze --version failed");
        let (_temp, paths, mut plan) = fixture();
        for name in [
            "space here",
            "percent%n",
            "dollar$HOME",
            "quote\"here",
            "back\\slash",
            "trailing\\",
            "trailing ",
        ] {
            let directory = paths.home.join(name);
            fs::create_dir(&directory).unwrap();
            plan.working_directory = directory.clone();
            plan.executable = directory.join("worker binary");
            crate::executable_fixture::write_executable(
                &plan.executable,
                b"#!/bin/sh\nexit 0\n",
                0o700,
            );
            let unit_path = paths.home.join("azami-verify.service");
            fs::write(&unit_path, unit(&paths, &plan).unwrap()).unwrap();
            let output = Command::new("systemd-analyze")
                .args(["verify", "--man=no", "--generators=no"])
                .arg(&unit_path)
                .env("LC_ALL", "C")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "verification failed for {name:?}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }

    #[test]
    fn unit_escapes_without_shell_or_secret_environment_and_uses_journal() {
        let (_temp, paths, mut plan) = fixture();
        plan.executable = paths.home.join("a space/%n/$HOME/quoted\"binary");
        let unit = String::from_utf8(unit(&paths, &plan).unwrap()).unwrap();
        assert!(unit.contains("%%n/$$HOME/quoted\\\"binary"));
        for expected in [
            "Type=exec",
            "Restart=no",
            "SendSIGKILL=no",
            "TimeoutStopSec=30",
            "StandardError=journal",
            "WantedBy=default.target",
            "\"/usr/bin/env\" \"-i\"",
        ] {
            assert!(unit.contains(expected), "{expected}");
        }
        assert!(!unit.contains("EnvironmentFile"));
        assert!(!unit.contains("ExecStop"));
        assert_eq!(
            control_arguments(&["start".into(), paths.label.clone()]),
            [
                "--user",
                "--no-pager",
                "--no-ask-password",
                "start",
                "azami-worker.service"
            ]
        );
    }

    struct Show {
        text: String,
        ok: bool,
        calls: RefCell<Vec<Vec<String>>>,
    }
    impl Control for Show {
        fn run(&self, args: &[String]) -> Result<(bool, String), Error> {
            self.calls.borrow_mut().push(args.to_vec());
            Ok((self.ok, self.text.clone()))
        }
    }
    #[test]
    fn inspection_rejects_missing_manager_foreign_fragment_dropins_and_stale_cache() {
        let (_temp, paths, plan) = fixture();
        let _lock = lock(&paths).unwrap();
        prepare_files(&paths, &plan).unwrap();
        let base = format!(
            "LoadState=loaded\nFragmentPath={}\nDropInPaths=\nNeedDaemonReload=no\nMainPID=42\nActiveState=active\n",
            paths.plist.display()
        );
        let show = |text, ok| Show {
            text,
            ok,
            calls: RefCell::new(Vec::new()),
        };
        let control = show(base.clone(), true);
        assert_eq!(inspect(&paths, &control).unwrap().unwrap().pid, Some(42));
        assert_eq!(control.calls.borrow()[0][0], "show");
        for text in [
            base.replace("DropInPaths=", "DropInPaths=/foreign.conf"),
            base.replace("NeedDaemonReload=no", "NeedDaemonReload=yes"),
            base.replace(&string(&paths.plist).unwrap(), "/foreign.service"),
        ] {
            assert!(matches!(
                inspect(&paths, &show(text, true)),
                Err(Error::DefinitionConflict)
            ));
        }
        let dirty = base.replace("NeedDaemonReload=no", "NeedDaemonReload=yes");
        assert!(inspect_unit(&paths, &show(dirty.clone(), true), true).is_err());
        let inactive = dirty
            .replace("MainPID=42", "MainPID=0")
            .replace("ActiveState=active", "ActiveState=inactive");
        assert!(inspect(&paths, &show(inactive.clone(), true)).is_err());
        assert_eq!(
            inspect_unit(&paths, &show(inactive.clone(), true), true)
                .unwrap()
                .unwrap()
                .state,
            "stopped"
        );
        let drop_in = inactive.replace("DropInPaths=", "DropInPaths=/foreign.conf");
        assert!(inspect_unit(&paths, &show(drop_in, true), true).is_err());
        assert!(matches!(
            inspect(&paths, &show(String::new(), false)),
            Err(Error::ManagerUnavailable)
        ));
        assert!(
            inspect(&paths, &show("LoadState=not-found\n".into(), true))
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn lifecycle_is_idempotent_graceful_and_retains_registration() {
        let (_temp, paths, plan) = fixture();
        let _lock = lock(&paths).unwrap();
        prepare_files(&paths, &plan).unwrap();
        let manager = loaded(&paths, &plan);
        start(&paths, &manager).await.unwrap();
        assert!(link_exists(&paths).unwrap());
        let count = manager.actions.borrow().len();
        start(&paths, &manager).await.unwrap();
        assert_eq!(manager.actions.borrow().len(), count);
        restart(&paths, &manager).await.unwrap();
        assert_eq!(
            manager
                .actions
                .borrow()
                .iter()
                .map(|args| args[0].as_str())
                .collect::<Vec<_>>(),
            [
                "daemon-reload",
                "start",
                "stop",
                "daemon-reload",
                "reset-failed",
                "start"
            ]
        );
        let retained = uninstall(&paths, &manager).await.unwrap();
        assert_eq!(retained.len(), 3);
        assert!(retained.iter().all(|p| fs::symlink_metadata(p).is_ok()));
        assert!(!paths.plist.exists());
        assert!(!paths.manifest().exists());
        assert!(!link_exists(&paths).unwrap());
        assert!(
            manager
                .actions
                .borrow()
                .iter()
                .flatten()
                .all(|arg| !arg.contains("linger") && arg != "--force" && arg != "restart")
        );
    }

    #[tokio::test]
    async fn failed_start_preserves_evidence_and_never_claims_running() {
        let (_temp, paths, plan) = fixture();
        let _lock = lock(&paths).unwrap();
        prepare_files(&paths, &plan).unwrap();
        let manager = loaded(&paths, &plan);
        manager.fail_start.set(true);
        let result = start(&paths, &manager).await;
        assert!(matches!(result, Err(Error::StartFailed)), "{result:?}");
        assert!(paths.plist.exists() && paths.manifest().exists());
        let observed = status(&paths, &manager).await.unwrap();
        assert_eq!(observed.manager, "systemd");
        assert_eq!(observed.pid, None);
        assert!(observed.running_build.is_none());
        assert!(observed.log_commands[0].starts_with("journalctl --user"));
        assert!(
            observed
                .linger_command
                .unwrap()
                .starts_with("loginctl enable-linger ")
        );
    }

    #[tokio::test(start_paused = true)]
    async fn stop_timeout_keeps_files_and_never_starts_a_replacement() {
        let (_temp, paths, plan) = fixture();
        let _lock = lock(&paths).unwrap();
        prepare_files(&paths, &plan).unwrap();
        let manager = loaded(&paths, &plan);
        manager.job.borrow_mut().as_mut().unwrap().pid = Some(123);
        manager.stubborn.set(true);
        assert!(matches!(
            restart(&paths, &manager).await,
            Err(Error::StopTimeout)
        ));
        assert!(paths.plist.exists() && paths.manifest().exists());
        assert_eq!(
            &*manager.actions.borrow(),
            &[vec![
                "stop".to_string(),
                "--no-block".into(),
                paths.label.clone()
            ]]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn uninstall_clears_an_owned_failed_unit_without_a_pid() {
        let (_temp, paths, plan) = fixture();
        let _lock = lock(&paths).unwrap();
        prepare_files(&paths, &plan).unwrap();
        enable(&paths).unwrap();
        let manager = loaded(&paths, &plan);
        manager.job.borrow_mut().as_mut().unwrap().state = "failed".into();
        manager.stubborn.set(true);

        let retained = uninstall(&paths, &manager).await.unwrap();

        assert_eq!(retained.len(), 3);
        assert!(!paths.plist.exists() && !paths.manifest().exists());
        assert!(!link_exists(&paths).unwrap());
        assert_eq!(
            manager
                .actions
                .borrow()
                .iter()
                .map(|args| args[0].as_str())
                .collect::<Vec<_>>(),
            ["stop", "reset-failed", "daemon-reload"]
        );
        assert_eq!(
            manager.actions.borrow()[1],
            ["reset-failed", paths.label.as_str()]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn uninstall_keeps_waiting_for_a_live_or_transitioning_unit() {
        for (state, pid) in [("failed", Some(123)), ("transitioning", None)] {
            let (_temp, paths, plan) = fixture();
            let _lock = lock(&paths).unwrap();
            prepare_files(&paths, &plan).unwrap();
            let manager = loaded(&paths, &plan);
            {
                let mut job = manager.job.borrow_mut();
                let observed = job.as_mut().unwrap();
                observed.state = state.into();
                observed.pid = pid;
            }
            manager.stubborn.set(true);

            assert!(matches!(
                uninstall(&paths, &manager).await,
                Err(Error::StopTimeout)
            ));
            assert!(paths.plist.exists() && paths.manifest().exists());
            assert_eq!(
                manager.actions.borrow().as_slice(),
                &[["stop", "--no-block", paths.label.as_str()]]
            );
        }
    }

    #[tokio::test]
    async fn uninstall_does_not_reset_a_foreign_failed_unit() {
        let (_temp, paths, plan) = fixture();
        let _lock = lock(&paths).unwrap();
        prepare_files(&paths, &plan).unwrap();
        let manager = loaded(&paths, &plan);
        {
            let mut job = manager.job.borrow_mut();
            let observed = job.as_mut().unwrap();
            observed.state = "failed".into();
            observed.path = paths.home.join("foreign.service");
        }

        assert!(matches!(
            uninstall(&paths, &manager).await,
            Err(Error::DefinitionConflict)
        ));
        assert!(manager.actions.borrow().is_empty());
        assert!(paths.plist.exists() && paths.manifest().exists());
    }

    #[tokio::test]
    async fn manifest_only_removal_and_post_uninstall_status_are_safe() {
        let (_temp, paths, plan) = fixture();
        let _lock = lock(&paths).unwrap();
        prepare_files(&paths, &plan).unwrap();
        fs::remove_file(&paths.plist).unwrap();
        let manager = Fake::default();
        let retained = uninstall(&paths, &manager).await.unwrap();
        assert_eq!(retained.len(), 1);
        let result = status(&paths, &manager).await.unwrap();
        assert!(!result.installed && !result.loaded);
        assert!(uninstall(&paths, &manager).await.unwrap().is_empty());
    }

    #[test]
    fn foreign_enable_link_and_concurrent_definition_are_never_replaced() {
        let (_temp, paths, plan) = fixture();
        let _lock = lock(&paths).unwrap();
        prepare_files(&paths, &plan).unwrap();
        let link = link(&paths);
        directory(link.parent().unwrap(), paths.uid, false).unwrap();
        std::os::unix::fs::symlink("/foreign", &link).unwrap();
        assert!(matches!(enable(&paths), Err(Error::DefinitionConflict)));
        assert_eq!(fs::read_link(link).unwrap(), PathBuf::from("/foreign"));
        fs::write(&paths.plist, b"independent definition").unwrap();
        assert!(matches!(
            prepare_files(&paths, &plan),
            Err(Error::DefinitionConflict)
        ));
        assert_eq!(fs::read(&paths.plist).unwrap(), b"independent definition");
    }
}
