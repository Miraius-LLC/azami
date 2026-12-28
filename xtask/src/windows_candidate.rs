//! Assemble the Windows archive retained by a candidate run.

use serde::Serialize;
use sha2::{Digest as _, Sha256};
use std::num::NonZeroU64;
use std::path::Path;
use std::process::{Command, Output};
use std::{env, fs, io};

pub(crate) const ARCHIVE: &str = "azami-x86_64-pc-windows-msvc.zip";
const FILES: [&str; 3] = ["LICENSE", "THIRD-PARTY-NOTICES.txt", "azami.exe"];

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Could not read candidate environment variable {0}: {1}")]
    Environment(&'static str, #[source] env::VarError),
    #[error("Expected a positive integer in {0}")]
    RunIdentity(&'static str),
    #[error("Expected a regular package input at {0}")]
    PackageInput(String),
    #[error("tar failed: {0}")]
    ArchiveTool(String),
    #[error("Expected Windows ZIP entries {FILES:?}, got {0:?}")]
    Contents(Vec<String>),
    #[error("Could not access Windows candidate files: {0}")]
    Io(#[from] io::Error),
    #[error("Could not encode Windows candidate evidence: {0}")]
    Evidence(#[from] serde_json::Error),
}

#[derive(Serialize)]
struct Evidence<'a> {
    run_id: NonZeroU64,
    run_attempt: NonZeroU64,
    commit: &'a str,
    version: &'a str,
    sha256: &'a str,
    authenticode: &'a str,
    authenticode_decision: &'a str,
}

pub fn package(root: &Path, exe: &Path, output: &Path) -> Result<(), Error> {
    let run_id = positive_id("GITHUB_RUN_ID")?;
    let run_attempt = positive_id("GITHUB_RUN_ATTEMPT")?;
    let commit = environment("EXPECTED_COMMIT")?;
    let sha256 = archive(root, exe, output)?;

    let evidence = Evidence {
        run_id,
        run_attempt,
        commit: &commit,
        version: env!("CARGO_PKG_VERSION"),
        sha256: &sha256,
        // The workflow checks the executable's signature before packaging.
        authenticode: "unsigned",
        authenticode_decision: "Unsigned for v0.0.3 (2026-12-28)",
    };
    let json = serde_json::to_string_pretty(&evidence)?;
    fs::write(output.join("windows-candidate.json"), format!("{json}\n"))?;
    Ok(())
}

fn environment(name: &'static str) -> Result<String, Error> {
    env::var(name).map_err(|error| Error::Environment(name, error))
}

fn positive_id(name: &'static str) -> Result<NonZeroU64, Error> {
    environment(name)?
        .parse()
        .map_err(|_| Error::RunIdentity(name))
}

fn archive(root: &Path, exe: &Path, output: &Path) -> Result<String, Error> {
    let exe = std::path::absolute(exe)?;
    let exe_dir = exe
        .parent()
        .filter(|_| exe.file_name().is_some_and(|name| name == "azami.exe"))
        .ok_or_else(|| Error::PackageInput(exe.display().to_string()))?;
    for path in [root.join(FILES[0]), root.join(FILES[1]), exe.clone()] {
        if !fs::symlink_metadata(&path)
            .is_ok_and(|metadata| metadata.is_file() && metadata.len() > 0)
        {
            return Err(Error::PackageInput(path.display().to_string()));
        }
    }
    fs::create_dir(output)?;
    let path = std::path::absolute(output)?.join(ARCHIVE);
    tar(tar_command()
        .args(["-a", "-cf"])
        .arg(&path)
        .arg("-C")
        .arg(root)
        .args(&FILES[..2])
        .arg("-C")
        .arg(exe_dir)
        .arg(FILES[2]))?;
    verify_archive(&path)?;

    let digest = Sha256::digest(fs::read(path)?);
    let sha256: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    fs::write(
        output.join(format!("{ARCHIVE}.sha256")),
        format!("{sha256}  {ARCHIVE}\n"),
    )?;
    Ok(sha256)
}

fn tar(command: &mut Command) -> Result<Output, Error> {
    let output = command.output()?;
    if !output.status.success() {
        return Err(Error::ArchiveTool(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ));
    }
    Ok(output)
}

fn tar_command() -> Command {
    // The native test job also puts Git for Windows utilities on PATH.
    // Use the OS-provided bsdtar for ZIP support in that job.
    #[cfg(windows)]
    if let Some(root) = env::var_os("SystemRoot") {
        return Command::new(Path::new(&root).join("System32/tar.exe"));
    }
    Command::new("tar")
}

fn verify_archive(path: &Path) -> Result<(), Error> {
    let output = tar(tar_command().arg("-tf").arg(path))?;
    verify_members(&String::from_utf8_lossy(&output.stdout))
}

fn verify_members(listing: &str) -> Result<(), Error> {
    let mut members: Vec<_> = listing.lines().collect();
    members.sort_unstable();
    if members != FILES {
        return Err(Error::Contents(
            members.into_iter().map(str::to_owned).collect(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_listing_requires_exactly_the_three_root_files() {
        verify_members("azami.exe\r\nLICENSE\r\nTHIRD-PARTY-NOTICES.txt\r\n").unwrap();
        for invalid in [
            "azami.exe\nLICENSE\n",
            "azami.exe\nLICENSE\nTHIRD-PARTY-NOTICES.txt\npopup/manifest.toml\n",
            "azami.exe\nLICENSE\nTHIRD-PARTY-NOTICES.txt\nazami.exe\n",
            "bin/azami.exe\nLICENSE\nTHIRD-PARTY-NOTICES.txt\n",
        ] {
            assert!(matches!(verify_members(invalid), Err(Error::Contents(_))));
        }
    }

    // macOS and Windows ship bsdtar, which can create and list ZIPs.
    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn packages_exact_files_and_checks_real_zip_contents() {
        let inputs = tempfile::tempdir().unwrap();
        for name in FILES {
            fs::write(inputs.path().join(name), name).unwrap();
        }
        fs::write(inputs.path().join("popup"), "unrelated").unwrap();
        let exe = inputs.path().join("azami.exe");
        let output = inputs.path().join("output");
        let sha256 = archive(inputs.path(), &exe, &output).unwrap();
        assert!(fs::read(output.join(ARCHIVE)).unwrap().starts_with(b"PK"));
        verify_archive(&output.join(ARCHIVE)).unwrap();
        assert_eq!(
            fs::read_to_string(output.join(format!("{ARCHIVE}.sha256"))).unwrap(),
            format!("{sha256}  {ARCHIVE}\n")
        );

        for (name, entries) in [
            ("missing.zip", &FILES[..2]),
            (
                "extra.zip",
                &["LICENSE", "THIRD-PARTY-NOTICES.txt", "azami.exe", "popup"][..],
            ),
        ] {
            let path = output.join(name);
            tar(tar_command()
                .current_dir(inputs.path())
                .args(["-a", "-cf"])
                .arg(&path)
                .args(entries))
            .unwrap();
            assert!(matches!(verify_archive(&path), Err(Error::Contents(_))));
        }
    }
}
