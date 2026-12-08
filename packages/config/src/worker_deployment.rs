//! Timing policy for Worker connections and server-side Worker leases.

use std::{num::NonZeroU64, time::Duration};

use serde::Deserialize;

/// Deployment-only overrides for a Node Worker.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkerDeployment {
    pub heartbeat_interval_ms: Option<NonZeroU64>,
    pub reconnect_initial_delay_ms: Option<NonZeroU64>,
    pub reconnect_max_delay_ms: Option<NonZeroU64>,
}

/// Values used by a Worker throughout the lifetime of its connection loop.
#[derive(Clone, Copy, Debug)]
pub struct WorkerTiming {
    pub heartbeat_interval_ms: NonZeroU64,
    pub reconnect_initial_delay: Duration,
    pub reconnect_max_delay: Duration,
}

impl WorkerDeployment {
    /// Apply deployment overrides. An inverted reconnect range is invalid.
    #[must_use]
    pub fn resolve(&self) -> Option<WorkerTiming> {
        let initial = self.reconnect_initial_delay_ms.map_or(100, NonZeroU64::get);
        let maximum = self.reconnect_max_delay_ms.map_or(2_000, NonZeroU64::get);
        (initial <= maximum).then_some(WorkerTiming {
            heartbeat_interval_ms: self
                .heartbeat_interval_ms
                .unwrap_or(NonZeroU64::new(5_000).unwrap()),
            reconnect_initial_delay: Duration::from_millis(initial),
            reconnect_max_delay: Duration::from_millis(maximum),
        })
    }
}

/// Resolve the server deployment's Worker lease window.
#[must_use]
pub fn worker_lease_timeout(value: Option<NonZeroU64>) -> Duration {
    Duration::from_millis(value.map_or(20_000, NonZeroU64::get))
}

/// Normalize a credential-free server origin before binding Worker enrollment to it.
pub fn canonical_worker_origin(input: &str) -> Option<String> {
    let origin = crate::schema::parse_origin(input).ok()?;
    Some(origin.origin().ascii_serialization())
}

/// Local enrollment state stored separately from configuration and its explanation.
pub struct WorkerIdentity {
    pub origin: String,
    pub credential: String,
}

impl WorkerIdentity {
    /// Read an existing owner-only enrollment.
    ///
    /// # Errors
    /// Returns an error for missing, unreadable or invalid saved enrollment.
    pub fn load(path: &std::path::Path) -> std::io::Result<Self> {
        use std::io::{Error, ErrorKind, Read as _};
        let file = std::fs::File::open(path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            if file.metadata()?.permissions().mode() & 0o077 != 0 {
                return Err(Error::new(
                    ErrorKind::PermissionDenied,
                    "Worker enrollment must be owner-only",
                ));
            }
        }
        let mut contents = String::new();
        file.take(4_097).read_to_string(&mut contents)?;
        let invalid = || Error::new(ErrorKind::InvalidData, "Invalid saved Worker enrollment");
        let (server, credential) = contents
            .trim_end_matches('\n')
            .split_once('\n')
            .ok_or_else(invalid)?;
        let origin = canonical_worker_origin(server).ok_or_else(invalid)?;
        if contents.len() > 4_096 || !valid_credential(credential) {
            return Err(invalid());
        }
        Ok(Self {
            origin,
            credential: credential.to_owned(),
        })
    }

    /// Save validated enrollment using a private file and an atomic replacement.
    ///
    /// # Errors
    /// Returns an error if enrollment cannot be saved privately.
    #[cfg(unix)]
    pub fn save(&self, path: &std::path::Path) -> std::io::Result<()> {
        use std::{
            fs,
            io::{Error, ErrorKind, Write as _},
            os::unix::fs::OpenOptionsExt as _,
        };
        let invalid = || Error::new(ErrorKind::InvalidInput, "Invalid Worker enrollment");
        let origin = canonical_worker_origin(&self.origin).ok_or_else(invalid)?;
        if !valid_credential(&self.credential) {
            return Err(invalid());
        }
        let parent = path.parent().ok_or_else(invalid)?;
        fs::create_dir_all(parent)?;
        let staged = path.with_extension(format!("new-{}", std::process::id()));
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&staged)?;
        let write = (|| {
            writeln!(file, "{origin}\n{}", self.credential)?;
            file.sync_all()?;
            fs::rename(&staged, path)
        })();
        if write.is_err() {
            let _ = fs::remove_file(staged);
        }
        write
    }

    #[cfg(not(unix))]
    pub fn save(&self, _path: &std::path::Path) -> std::io::Result<()> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "Protected Worker enrollment is unavailable on this platform",
        ))
    }
}

fn valid_credential(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-._~+/=".contains(&byte))
}
