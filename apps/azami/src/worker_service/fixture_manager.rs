use super::*;
use std::cell::Cell;

/// A process-local fake. It records operations and cannot start or signal a process.
pub(super) struct FixtureManager {
    home: PathBuf,
    running: Cell<bool>,
}

impl FixtureManager {
    pub(super) fn new(home: &Path) -> Result<Option<Self>, Error> {
        if !azami_config::TEST_FIXTURES_ENABLED {
            return Ok(None);
        }
        let Some(root) = std::env::var_os("AZAMI_TEST_SERVICE_HOME").map(PathBuf::from) else {
            return Ok(None);
        };
        if root != home || !root.join(".azami-service-fixture").is_file() {
            return Err(Error::ConfigurationInvalid);
        }
        Ok(Some(Self {
            home: root,
            running: Cell::new(false),
        }))
    }

    fn record(&self, line: &str) -> Result<(), Error> {
        use std::io::Write as _;

        let mut log = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.home.join("service-fixture.log"))
            .map_err(|_| Error::OperationFailed)?;
        writeln!(log, "{line}").map_err(|_| Error::OperationFailed)
    }
}

impl Manager for FixtureManager {
    fn inspect(&self, paths: &Paths) -> Result<Option<Job>, Error> {
        self.record(&format!("inspect {}", paths.label))?;
        if !self.running.get() {
            return Ok(None);
        }
        let manifest = read_manifest(paths)?.ok_or(Error::ConfigurationInvalid)?;
        Ok(Some(Job {
            path: paths.plist.clone(),
            arguments: arguments(paths, &manifest.plan)?,
            pid: Some(std::process::id()),
            state: "running".into(),
        }))
    }

    fn action(&self, args: &[String]) -> Result<(), Error> {
        self.record(&args.join(" "))?;
        self.running.set(match args.first().map(String::as_str) {
            Some("bootstrap" | "start" | "kickstart") => true,
            Some("kill" | "bootout" | "stop") => false,
            Some("enable" | "disable" | "daemon-reload") => return Ok(()),
            _ => return Err(Error::OperationFailed),
        });
        Ok(())
    }
}
