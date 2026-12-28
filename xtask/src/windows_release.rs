//! Verify the approved candidate bytes before GitHub Release creation.

use crate::{release_version::publication_version, windows_candidate::ARCHIVE};
use serde_json::Value;
use sha2::{Digest as _, Sha256};
use std::{fs, io, num::NonZeroU64, path::Path, process::Command};

const REPO: &str = "Miraius-LLC/azami";
const WORKFLOW: &str = ".github/workflows/platform-check.yml";
const EVIDENCE: &str = "windows-candidate.json";
const JOBS: [&str; 4] = [
    "Linux (PostgreSQL 19)",
    "Windows MSVC",
    "Windows candidate ZIP",
    "macOS",
];

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Windows release verification failed: {0}")]
    Mismatch(&'static str),
    #[error(
        "{problem} tag annotation field {key}. Expected `{key}: {form}`. See docs/release-candidates.md#prepare-before-tagging."
    )]
    Annotation {
        problem: &'static str,
        key: &'static str,
        form: &'static str,
    },
    #[error("GitHub CLI operation failed: {0}")]
    GitHub(String),
    #[error("Could not access Windows release files: {0}")]
    Io(#[from] io::Error),
    #[error("Could not read Windows release evidence: {0}")]
    Json(#[from] serde_json::Error),
}

struct Candidate<'a> {
    run: NonZeroU64,
    attempt: NonZeroU64,
    sha256: &'a str,
}

impl<'a> Candidate<'a> {
    fn from_annotation(annotation: &'a str) -> Result<Self, Error> {
        let run = annotation_id(annotation, "Windows-Candidate-Run")?;
        let attempt = annotation_id(annotation, "Windows-Candidate-Attempt")?;
        let sha256 = annotation_value(
            annotation,
            "Windows-Candidate-SHA256",
            "<64 lowercase hexadecimal digits>",
            |value| lower_hex(value, 64).then_some(value),
        )?;
        Ok(Self {
            run,
            attempt,
            sha256,
        })
    }

    fn verify_run(&self, run: &Value, commit: &str) -> Result<(), Error> {
        require(
            run["repository"]["full_name"] == REPO && run["head_repository"]["full_name"] == REPO,
            "candidate repository",
        )?;
        // GitHub's path can also include the repository and a ref suffix.
        let path = run["path"].as_str().unwrap_or_default();
        let path = path.split_once('@').map_or(path, |(path, _)| path);
        let qualified = path
            .strip_prefix(REPO)
            .and_then(|path| path.strip_prefix('/'));
        require(
            (path == WORKFLOW || qualified == Some(WORKFLOW))
                && run["event"] == "workflow_dispatch",
            "candidate workflow or dispatch event",
        )?;
        require(run["id"] == self.run.get(), "candidate run ID")?;
        require(
            run["run_attempt"] == self.attempt.get(),
            "candidate run attempt",
        )?;
        require(run["head_sha"] == commit, "candidate run commit")?;
        require(succeeded(run), "candidate run did not succeed")
    }

    fn verify_jobs(&self, evidence: &Value, commit: &str) -> Result<(), Error> {
        let jobs = evidence["jobs"]
            .as_array()
            .ok_or(Error::Mismatch("candidate jobs missing"))?;
        let mut names: Vec<_> = jobs.iter().filter_map(|job| job["name"].as_str()).collect();
        names.sort_unstable();
        require(
            evidence["total_count"] == JOBS.len() && jobs.len() == JOBS.len() && names == JOBS,
            "candidate jobs must include all three checks and the Windows package",
        )?;
        for job in jobs {
            require(job["run_id"] == self.run.get(), "candidate job run ID")?;
            require(
                job["run_attempt"] == self.attempt.get(),
                "candidate job run attempt",
            )?;
            require(job["head_sha"] == commit, "candidate job commit")?;
            require(succeeded(job), "candidate job did not succeed")?;
        }
        Ok(())
    }

    fn verify_artifact(&self, directory: &Path, commit: &str, version: &str) -> Result<(), Error> {
        let sidecar = format!("{ARCHIVE}.sha256");
        for name in [ARCHIVE, &sidecar, EVIDENCE] {
            require(
                fs::symlink_metadata(directory.join(name))?.is_file(),
                "candidate artifact contains a non-regular file",
            )?;
        }
        require(
            fs::read_dir(directory)?.count() == 3,
            "unexpected candidate artifact contents",
        )?;
        let evidence: Value = serde_json::from_slice(&fs::read(directory.join(EVIDENCE))?)?;
        require(evidence["run_id"] == self.run.get(), "artifact run ID")?;
        require(
            evidence["run_attempt"] == self.attempt.get(),
            "artifact run attempt",
        )?;
        require(evidence["commit"] == commit, "artifact commit")?;
        require(evidence["version"] == version, "artifact version")?;
        require(
            evidence["sha256"] == self.sha256,
            "artifact evidence digest",
        )?;
        let digest = Sha256::digest(fs::read(directory.join(ARCHIVE))?);
        let digest: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        require(
            digest == self.sha256,
            "ZIP digest differs from the approved digest",
        )?;
        require(
            fs::read_to_string(directory.join(&sidecar))? == format!("{digest}  {ARCHIVE}\n"),
            "ZIP checksum sidecar",
        )
    }
}

pub fn verify(tag: &str, commit: &str, output: &Path) -> Result<(), Error> {
    prepare(tag, commit, output, |args| {
        let result = Command::new("gh").args(args).output()?;
        if !result.status.success() {
            return Err(Error::GitHub(
                String::from_utf8_lossy(&result.stderr).trim().to_owned(),
            ));
        }
        Ok(result.stdout)
    })
}

fn prepare(
    tag: &str,
    commit: &str,
    output: &Path,
    mut gh: impl FnMut(&[&str]) -> Result<Vec<u8>, Error>,
) -> Result<(), Error> {
    let version = publication_version(tag).ok_or(Error::Mismatch("invalid release tag"))?;
    require(lower_hex(commit, 40), "invalid release commit")?;
    let reference: Value =
        serde_json::from_slice(&gh(&["api", &format!("repos/{REPO}/git/ref/tags/{tag}")])?)?;
    let tag_sha = reference["object"]["sha"]
        .as_str()
        .filter(|sha| lower_hex(sha, 40))
        .ok_or(Error::Mismatch("invalid tag object ID"))?;
    require(
        reference["ref"] == format!("refs/tags/{tag}") && reference["object"]["type"] == "tag",
        "release requires the exact annotated tag",
    )?;
    let annotation: Value =
        serde_json::from_slice(&gh(&["api", &format!("repos/{REPO}/git/tags/{tag_sha}")])?)?;
    require(
        annotation["sha"] == tag_sha && annotation["tag"] == tag,
        "release tag object does not match the requested tag",
    )?;
    require(
        annotation["object"]["type"] == "commit" && annotation["object"]["sha"] == commit,
        "annotated tag commit",
    )?;
    let candidate = Candidate::from_annotation(annotation["message"].as_str().unwrap_or_default())?;
    let attempt_api = format!(
        "repos/{REPO}/actions/runs/{}/attempts/{}",
        candidate.run, candidate.attempt
    );
    candidate.verify_run(
        &serde_json::from_slice(&gh(&["api", &attempt_api])?)?,
        commit,
    )?;
    let jobs = gh(&["api", &format!("{attempt_api}/jobs?per_page=100")])?;
    candidate.verify_jobs(&serde_json::from_slice(&jobs)?, commit)?;

    let artifact_name = format!("windows-candidate-{}-{}", candidate.run, candidate.attempt);
    let artifacts: Value = serde_json::from_slice(&gh(&[
        "api",
        &format!(
            "repos/{REPO}/actions/runs/{}/artifacts?name={artifact_name}",
            candidate.run
        ),
    ])?)?;
    let entries = artifacts["artifacts"]
        .as_array()
        .ok_or(Error::Mismatch("candidate artifact list missing"))?;
    require(
        artifacts["total_count"] == 1
            && entries.len() == 1
            && entries[0]["name"] == artifact_name
            && entries[0]["expired"] == false,
        "expected one retained artifact for the approved run and attempt",
    )?;
    let download = tempfile::tempdir()?;
    gh(&[
        "run",
        "download",
        &candidate.run.to_string(),
        "--repo",
        REPO,
        "--name",
        &artifact_name,
        "--dir",
        path_text(download.path())?,
    ])?;
    candidate.verify_artifact(download.path(), commit, version)?;
    let attestations: Vec<Value> = serde_json::from_slice(&gh(&[
        "attestation",
        "verify",
        path_text(&download.path().join(ARCHIVE))?,
        "--repo",
        REPO,
        "--signer-workflow",
        &format!("{REPO}/{WORKFLOW}"),
        "--source-digest",
        commit,
        "--format",
        "json",
    ])?)?;
    let invocation = format!(
        "https://github.com/{REPO}/actions/runs/{}/attempts/{}",
        candidate.run, candidate.attempt
    );
    require(
        attestations.iter().any(|attestation| {
            let result = &attestation["verificationResult"];
            // Bind the statement's invocation to the issuer-backed certificate claim.
            result["statement"]["predicate"]["runDetails"]["metadata"]["invocationId"] == invocation
                && result["signature"]["certificate"]["runInvocationURI"] == invocation
        }),
        "no verified provenance from the approved run and attempt",
    )?;

    fs::create_dir(output)?;
    for name in [ARCHIVE, &format!("{ARCHIVE}.sha256")] {
        fs::copy(download.path().join(name), output.join(name))?;
    }
    Ok(())
}

pub(crate) fn check_annotation(annotation: &str) -> Result<(), Error> {
    Candidate::from_annotation(annotation).map(|_| ())
}

fn annotation_value<'a, T>(
    annotation: &'a str,
    key: &'static str,
    form: &'static str,
    parse: impl FnOnce(&'a str) -> Option<T>,
) -> Result<T, Error> {
    let error = |problem| Error::Annotation { problem, key, form };
    let mut lines = annotation.lines().filter(|line| {
        line.trim_start()
            .strip_prefix(key)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with([':', ' ', '\t']))
    });
    let line = lines.next().ok_or_else(|| error("Missing"))?;
    if lines.next().is_some() {
        return Err(error("Duplicate"));
    }
    line.strip_prefix(key)
        .and_then(|rest| rest.strip_prefix(':'))
        .and_then(|value| parse(value.trim()))
        .ok_or_else(|| error("Invalid"))
}

fn annotation_id(annotation: &str, key: &'static str) -> Result<NonZeroU64, Error> {
    annotation_value(
        annotation,
        key,
        "<positive decimal integer without leading zeros>",
        |value| {
            let id: NonZeroU64 = value.parse().ok()?;
            (id.to_string() == value).then_some(id)
        },
    )
}

fn lower_hex(value: &str, length: usize) -> bool {
    value.len() == length
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn path_text(path: &Path) -> Result<&str, Error> {
    path.to_str()
        .ok_or(Error::Mismatch("candidate path is not UTF-8"))
}

fn succeeded(value: &Value) -> bool {
    value["status"] == "completed" && value["conclusion"] == "success"
}

fn require(condition: bool, description: &'static str) -> Result<(), Error> {
    if condition {
        Ok(())
    } else {
        Err(Error::Mismatch(description))
    }
}

#[cfg(test)]
mod tests;
