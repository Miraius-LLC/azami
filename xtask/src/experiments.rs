//! Reproduction tools for the recorded experiments.
mod help_trial;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod native;
mod report_migration;

use sha2::{Digest as _, Sha256};
use std::{
    fs::File,
    io::{self, Read},
    path::Path,
    process::{Child, Command, ExitCode, ExitStatus, Stdio},
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Invalid(String),
}

fn invalid(message: impl Into<String>) -> Error {
    Error::Invalid(message.into())
}

fn digest(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut result = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(result, "{byte:02x}").unwrap();
    }
    result
}

fn file_digest(path: &Path) -> io::Result<(u64, String)> {
    let mut hash = Sha256::new();
    let mut file = File::open(path)?;
    let mut buffer = [0; 65536];
    let mut bytes = 0;
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
        bytes += count as u64;
    }
    Ok((bytes, hex(&hash.finalize())))
}

fn wait(child: &mut Child, budget: Duration) -> io::Result<Option<ExitStatus>> {
    let deadline = Instant::now() + budget;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        if Instant::now() >= deadline {
            child.kill()?;
            child.wait()?;
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn command_output(command: &mut Command, timeout: Duration) -> Result<Vec<u8>> {
    let stdout = tempfile::tempfile()?;
    let stderr = tempfile::tempfile()?;
    let mut child = command
        .stdin(Stdio::null())
        .stdout(stdout.try_clone()?)
        .stderr(stderr.try_clone()?)
        .spawn()?;
    let status = wait(&mut child, timeout)?.ok_or_else(|| invalid("command timed out"))?;
    if !status.success() {
        return Err(invalid(format!(
            "{status}: {}",
            String::from_utf8_lossy(&read_output(stderr)?)
        )));
    }
    Ok(read_output(stdout)?)
}

fn read_output(mut file: File) -> io::Result<Vec<u8>> {
    use std::io::Seek as _;
    file.rewind()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

pub(super) fn run(mut args: impl Iterator<Item = String>) -> ExitCode {
    let name = args.next();
    let args: Vec<_> = args.collect();
    let result = match (name.as_deref(), args.as_slice()) {
        (Some("help-capture"), [binary, paths, output]) => {
            help_trial::capture(binary.as_ref(), paths.as_ref(), output.as_ref())
        }
        (Some("help-evidence"), [mode, root, manifest]) => {
            help_trial::evidence(mode, root.as_ref(), manifest.as_ref())
        }
        (Some("help-score"), [rubric, hash, labels]) => {
            help_trial::score(rubric.as_ref(), hash, labels.as_ref())
        }
        (Some("direct-report-migration"), []) => report_migration::run(),
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        (Some(name), args) => native::run(name, args),
        #[allow(unreachable_patterns)]
        _ => Err(invalid("unknown experiment or invalid arguments")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
