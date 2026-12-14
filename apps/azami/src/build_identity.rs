//! Safe startup identity, independent of connection and credential configuration.
use azami_cli::build_identity::{COMMIT, SOURCE_STATE, VERSION};
use std::{
    io::{self, Write},
    time::{SystemTime, UNIX_EPOCH},
};

pub fn log(role: &str) {
    let started_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|time| time.as_millis().to_string())
        .unwrap_or_else(|_| "null".into());
    let record = record(role, std::process::id(), &started_at);
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    if role == "worker" {
        super::worker_service::save_identity(&record);
    }
    // Every string is a fixed role or validated build metadata, never configuration.
    let _ = writeln!(io::stderr().lock(), "{record}");
}

fn record(role: &str, pid: u32, started_at: &str) -> String {
    format!(
        "{{\"event\":\"build_identity\",\"role\":\"{role}\",\"pid\":{pid},\"started_at_unix_ms\":{started_at},\"version\":\"{VERSION}\",\"commit\":\"{COMMIT}\",\"source_state\":\"{SOURCE_STATE}\"}}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_has_only_identity_fields() {
        let record = record("worker", 42, "123456789");
        assert!(record.starts_with("{\"event\":\"build_identity\",\"role\":\"worker\",\"pid\":42,\"started_at_unix_ms\":123456789,"));
        assert!(record.contains(&format!("\"version\":\"{VERSION}\"")));
        assert!(record.ends_with(&format!("\"source_state\":\"{SOURCE_STATE}\"}}")));
        assert!(!record.contains("token"));
        assert!(!record.contains("server_url"));
    }
}
