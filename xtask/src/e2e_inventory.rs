//! The E2E runner resolves and versions each registered tool before starting scenes.

use std::{
    env, io,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Clone)]
pub(super) struct Tool {
    pub name: String,
    pub executable: String,
    pub override_key: String,
    pub setup: String,
    pub capabilities: String,
}

pub(super) struct Installed {
    pub path: PathBuf,
    pub version: String,
}

impl Tool {
    pub fn parse(fields: &[&str]) -> io::Result<Self> {
        let [name, executable, override_key, setup, capabilities] = fields else {
            return Err(io::Error::other("invalid E2E tool registration"));
        };
        Ok(Self {
            name: (*name).into(),
            executable: (*executable).into(),
            override_key: (*override_key).into(),
            setup: (*setup).into(),
            capabilities: (*capabilities).into(),
        })
    }

    pub fn probe(&self) -> io::Result<Installed> {
        let missing = || {
            io::Error::other(format!(
                "{} is unavailable. {}",
                self.executable, self.setup
            ))
        };
        let path = if let Some(path) = env::var_os(&self.override_key) {
            PathBuf::from(path)
        } else {
            let executable = format!("{}{}", self.executable, env::consts::EXE_SUFFIX);
            env::var_os("PATH")
                .into_iter()
                .flat_map(|path| env::split_paths(&path).collect::<Vec<_>>())
                .map(|directory| directory.join(&executable))
                .find(|path| runnable(path))
                .ok_or_else(missing)?
        };
        let path = path.canonicalize().map_err(|_| missing())?;
        if !runnable(&path) {
            return Err(missing());
        }
        let version = version(&path).map_err(|_| missing())?;
        Ok(Installed { path, version })
    }

    pub fn supports(&self, capability: &str) -> bool {
        self.capabilities
            .split(',')
            .any(|value| value == capability)
    }
}

fn runnable(path: &Path) -> bool {
    path.metadata().is_ok_and(|metadata| {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
        }
        #[cfg(not(unix))]
        metadata.is_file()
    })
}

fn version(path: &Path) -> io::Result<String> {
    let output = Command::new(path).arg("--version").output()?;
    let version = String::from_utf8_lossy(&output.stdout);
    let version = version.lines().next().unwrap_or_default().trim();
    if output.status.success() && !version.is_empty() {
        Ok(version.into())
    } else {
        Err(io::Error::other("version probe failed"))
    }
}

pub(super) fn postgres() -> io::Result<Installed> {
    let missing = || {
        io::Error::other(
            "PostgreSQL 19 is unavailable. Install PostgreSQL 19 and put pg_config on PATH or set AZAMI_E2E_POSTGRES_BIN",
        )
    };
    let path = if let Some(path) = env::var_os("AZAMI_E2E_POSTGRES_BIN") {
        PathBuf::from(path)
    } else {
        let output = Command::new("pg_config")
            .arg("--bindir")
            .output()
            .map_err(|_| missing())?;
        if !output.status.success() {
            return Err(missing());
        }
        PathBuf::from(String::from_utf8_lossy(&output.stdout).trim())
    };
    let path = path.canonicalize().map_err(|_| missing())?;
    let check = |name| {
        let executable = path.join(format!("{name}{}", env::consts::EXE_SUFFIX));
        version(&executable)
            .ok()
            .filter(|version| version.starts_with(&format!("{name} (PostgreSQL) 19.")))
            .ok_or_else(missing)
    };
    let version = check("postgres")?;
    check("initdb")?;
    Ok(Installed { path, version })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uninstalled_registration_reports_its_setup() -> io::Result<()> {
        let tool = Tool::parse(&[
            "example",
            "azami-e2e-agent-not-installed-54ec",
            "AZAMI_TEST_AGENT_NOT_INSTALLED_54EC",
            "Install the example CLI and put it on PATH.",
            "real",
        ])?;
        let failure = tool.probe().err().expect("the test binary must not exist");
        assert_eq!(
            failure.to_string(),
            "azami-e2e-agent-not-installed-54ec is unavailable. Install the example CLI and put it on PATH."
        );
        Ok(())
    }
}
