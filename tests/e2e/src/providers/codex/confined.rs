use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{self, Write},
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
};

pub(crate) fn run(args: &[std::ffi::OsString]) -> Option<io::Result<()>> {
    if Path::new(args.first()?).file_name()? != "codex" {
        return None;
    }
    let profile = PathBuf::from(env::var_os("AZAMI_E2E_AGENT_POLICY")?);
    let codex = env::var_os("AZAMI_E2E_REAL_PROVIDER")?;
    Some(confined(profile, codex, &args[1..]))
}

fn confined(
    profile: PathBuf,
    codex: std::ffi::OsString,
    args: &[std::ffi::OsString],
) -> io::Result<()> {
    let confined = profile.with_extension(format!("{}.sb", std::process::id()));
    fs::copy(&profile, &confined)?;
    if args.first().is_some_and(|arg| arg == "app-server")
        && args.get(1).is_some_and(|arg| arg == "--listen")
        && let Some(path) = args
            .get(2)
            .and_then(|arg| arg.to_str())
            .and_then(|arg| arg.strip_prefix("unix://"))
    {
        let path = Path::new(path);
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("missing socket parent"))?
            .canonicalize()?;
        let socket = parent.join("app.sock");
        fs::write(
            profile.with_extension("endpoint"),
            path.as_os_str().as_encoded_bytes(),
        )?;
        let hash = Sha256::digest(socket.as_os_str().as_encoded_bytes());
        let shared = PathBuf::from(format!(
            "/private/tmp/codex-daemon-{}",
            rustix::process::geteuid().as_raw()
        ));
        let physical = shared.join(
            hash.iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>(),
        );
        let lock = physical.with_extension("lock");
        writeln!(
            fs::OpenOptions::new().append(true).open(&confined)?,
            "(allow file-write* (literal {}) (literal {}) (literal {}))",
            serde_json::json!(socket),
            serde_json::json!(physical),
            serde_json::json!(lock)
        )?;
    }
    Err(Command::new("/usr/bin/sandbox-exec")
        .env("RUST_LOG", "error")
        .arg("-f")
        .arg(confined)
        .arg(codex)
        .args(args)
        .exec())
}
