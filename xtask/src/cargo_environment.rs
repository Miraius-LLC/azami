//! Cargo commands that share build output with Cargo runs outside xtask.
use std::process::Command;

pub fn cargo() -> Command {
    let mut command = Command::new("cargo");
    // `cargo run` describes xtask's own package in these variables. Build scripts
    // that watch them would rebuild on every switch between xtask and plain Cargo.
    for (key, _) in std::env::vars_os() {
        let name = key.to_string_lossy();
        if name.starts_with("CARGO_PKG_") || name.starts_with("CARGO_MANIFEST_") {
            command.env_remove(key);
        }
    }
    command
}

#[cfg(test)]
mod tests {
    #[test]
    fn child_cargo_does_not_inherit_the_package_description() {
        // Cargo and nextest describe this test's package the same way.
        assert!(std::env::var_os("CARGO_MANIFEST_DIR").is_some());
        assert!(std::env::var_os("CARGO_PKG_NAME").is_some());
        let command = super::cargo();
        let removed: Vec<_> = command
            .get_envs()
            .map(|(key, value)| {
                assert_eq!(value, None);
                key.to_string_lossy()
            })
            .collect();
        assert!(removed.iter().any(|key| key == "CARGO_MANIFEST_DIR"));
        assert!(removed.iter().any(|key| key == "CARGO_PKG_NAME"));
        assert!(
            removed
                .iter()
                .all(|key| key.starts_with("CARGO_PKG_") || key.starts_with("CARGO_MANIFEST_")),
            "{removed:?}"
        );
    }
}
