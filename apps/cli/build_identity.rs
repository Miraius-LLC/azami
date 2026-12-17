//! Build-input identity discovery. No runtime Git access or repository writes.
use std::{env, fs, path::Path, process::Command};

pub const INPUTS: &[&str] = &[
    "apps",
    "packages",
    "domain",
    "plugins",
    "locales",
    "xtask",
    "assets/brand",
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    ".cargo",
    ".config/clippy.toml",
];

#[derive(Debug, thiserror::Error)]
pub enum BuildIdentityError {
    #[error("Invalid {0}; provide a full hexadecimal commit or clean, dirty, unknown source state")]
    InvalidOverride(&'static str),
    #[error("Could not write build identity: {0}")]
    Io(#[from] std::io::Error),
}

fn git(root: &Path, args: &[&str]) -> Option<String> {
    let mut command = Command::new("git");
    // Git hooks export repository selection and config. Discover only `root`.
    for (key, _) in env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            command.env_remove(key);
        }
    }
    let output = command
        .arg("--no-optional-locks")
        .args(args)
        .current_dir(root)
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8(output.stdout).ok())?
        .map(|text| text.trim().to_owned())
}

fn valid_commit(value: &str) -> bool {
    matches!(value.len(), 40 | 64) && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub fn overrides(
    commit: Option<&str>,
    state: Option<&str>,
) -> Result<Option<(String, String)>, BuildIdentityError> {
    if commit.is_some_and(|value| !valid_commit(value)) {
        return Err(BuildIdentityError::InvalidOverride("AZAMI_BUILD_COMMIT"));
    }
    if state.is_some_and(|value| !matches!(value, "clean" | "dirty" | "unknown")) {
        return Err(BuildIdentityError::InvalidOverride(
            "AZAMI_BUILD_SOURCE_STATE",
        ));
    }
    Ok(match (commit, state) {
        (None, None) => None,
        (Some(commit), state) => Some((commit.to_owned(), state.unwrap_or("unknown").to_owned())),
        (None, Some(_)) => Some(("unknown".into(), "unknown".into())),
    })
}

pub fn discover(root: &Path) -> (String, String) {
    // A source archive nested in an unrelated checkout is not that checkout's build.
    let owned = git(root, &["rev-parse", "--show-toplevel"])
        .and_then(|path| fs::canonicalize(path).ok())
        == fs::canonicalize(root).ok();
    if !owned {
        return ("unknown".into(), "unknown".into());
    }
    let Some(commit) = git(root, &["rev-parse", "HEAD"]).filter(|value| valid_commit(value)) else {
        return ("unknown".into(), "unknown".into());
    };
    let mut args = vec!["status", "--porcelain", "--untracked-files=all", "--"];
    args.extend_from_slice(INPUTS);
    let state = match git(root, &args) {
        Some(status) if status.is_empty() => "clean",
        Some(_) => "dirty",
        None => "unknown",
    };
    (commit, state.into())
}

pub fn generate(root: &Path, output: &Path, version: &str) -> Result<(), BuildIdentityError> {
    // Track the build script's checkout at compile time as well as its inputs.
    println!(
        "cargo:rerun-if-changed={}/build.rs",
        env!("CARGO_MANIFEST_DIR")
    );
    for key in [
        "CARGO_MANIFEST_DIR",
        "AZAMI_BUILD_COMMIT",
        "AZAMI_BUILD_SOURCE_STATE",
    ] {
        println!("cargo:rerun-if-env-changed={key}");
    }
    for path in INPUTS {
        let path = root.join(path);
        if path.exists() {
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }
    if root.join(".git").is_file() {
        println!("cargo:rerun-if-changed={}", root.join(".git").display());
    }
    let mut refs = vec![
        "index".to_owned(),
        "HEAD".to_owned(),
        "logs/HEAD".to_owned(),
        "packed-refs".to_owned(),
    ];
    if let Some(branch) = git(root, &["symbolic-ref", "-q", "HEAD"]) {
        refs.push(branch);
    }
    for name in refs {
        if let Some(path) = git(root, &["rev-parse", "--git-path", &name]) {
            let path = root.join(path);
            if path.exists() {
                println!("cargo:rerun-if-changed={}", path.display());
            }
        }
    }
    let read = |key| match env::var(key) {
        Ok(value) => Ok(Some(value)),
        Err(env::VarError::NotPresent) => Ok(None),
        Err(_) => Err(BuildIdentityError::InvalidOverride(key)),
    };
    let commit = read("AZAMI_BUILD_COMMIT")?;
    let state = read("AZAMI_BUILD_SOURCE_STATE")?;
    let (commit, state) =
        overrides(commit.as_deref(), state.as_deref())?.unwrap_or_else(|| discover(root));
    let display = if version.contains('-') {
        format!("{version} (commit {commit}; source {state})")
    } else {
        version.to_owned()
    };
    let content = format!(
        "pub const COMMIT: &str = {commit:?};\npub const SOURCE_STATE: &str = {state:?};\npub const VERSION: &str = {version:?};\npub const DISPLAY_VERSION: &str = {display:?};\n"
    );
    if fs::read_to_string(output).ok().as_deref() != Some(&content) {
        fs::write(output, content)?;
    }
    Ok(())
}
