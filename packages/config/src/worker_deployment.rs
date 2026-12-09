//! Worker deployment settings and timing policy for Worker connections and leases.

use std::{num::NonZeroU64, time::Duration};

use serde::Deserialize;

/// Deployment-only overrides for a Node Worker.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkerDeployment {
    pub heartbeat_interval_ms: Option<NonZeroU64>,
    pub reconnect_initial_delay_ms: Option<NonZeroU64>,
    pub reconnect_max_delay_ms: Option<NonZeroU64>,
    pub provider_socket: Option<std::path::PathBuf>,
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

/// Read the non-secret server origin selected by the last successful Worker enrollment.
pub fn load_worker_origin(path: &std::path::Path) -> std::io::Result<String> {
    use std::io::{Error, ErrorKind, Read as _};

    let mut value = String::new();
    std::fs::File::open(path)?
        .take(4_097)
        .read_to_string(&mut value)?;
    canonical_worker_origin(value.trim_end_matches('\n'))
        .filter(|_| value.len() <= 4_096)
        .ok_or_else(|| Error::new(ErrorKind::InvalidData, "Invalid saved Worker origin"))
}

/// Remember the selected origin atomically. Credential material belongs to CredentialStore.
pub fn save_worker_origin(path: &std::path::Path, origin: &str) -> std::io::Result<()> {
    use std::{
        fs,
        io::{Error, ErrorKind, Write as _},
    };

    let invalid = || {
        Error::new(
            ErrorKind::InvalidInput,
            "Invalid Worker origin path or value",
        )
    };
    let origin = canonical_worker_origin(origin).ok_or_else(invalid)?;
    fs::create_dir_all(path.parent().ok_or_else(invalid)?)?;
    let staged = path.with_extension(format!("new-{}", std::process::id()));
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&staged)?;
    let write = (|| {
        writeln!(file, "{origin}")?;
        file.sync_all()?;
        fs::rename(&staged, path)
    })();
    if write.is_err() {
        let _ = fs::remove_file(staged);
    }
    write
}
