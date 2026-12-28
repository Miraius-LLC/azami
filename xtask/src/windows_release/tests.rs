use super::*;
use serde_json::json;

const TAG: &str = "v0.0.3-rc.1";
const COMMIT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const TAG_SHA: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const ZIP: &[u8] = b"fixture candidate bytes";
const INVOCATION: &str = "https://github.com/Miraius-LLC/azami/actions/runs/1234/attempts/2";

struct Fixture {
    reference: Value,
    tag: Value,
    run: Value,
    jobs: Value,
    artifacts: Value,
    evidence: Value,
    zip: Vec<u8>,
    sidecar: String,
    allow_download: bool,
    allow_attestation: bool,
    invocation: &'static str,
    certified_invocation: &'static str,
}

impl Fixture {
    fn new() -> Self {
        let digest: String = Sha256::digest(ZIP)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let jobs: Vec<_> = JOBS
            .iter()
            .map(|name| {
                json!({
                    "name": name, "run_id": 1234, "run_attempt": 2, "head_sha": COMMIT,
                    "status": "completed", "conclusion": "success"
                })
            })
            .collect();
        Self {
            reference: json!({
                "ref": format!("refs/tags/{TAG}"), "object": {"type": "tag", "sha": TAG_SHA}
            }),
            tag: json!({
                "sha": TAG_SHA, "tag": TAG, "object": {"type": "commit", "sha": COMMIT},
                "message": format!("Release notes\n\nWindows-Candidate-Run: 1234\nWindows-Candidate-Attempt: 2\nWindows-Candidate-SHA256: {digest}\n")
            }),
            run: json!({
                "id": 1234, "run_attempt": 2, "repository": {"full_name": REPO},
                "head_repository": {"full_name": REPO}, "path": WORKFLOW, "head_sha": COMMIT,
                "event": "workflow_dispatch", "conclusion": "success", "status": "completed"
            }),
            jobs: json!({"total_count": jobs.len(), "jobs": jobs}),
            artifacts: json!({"total_count": 1, "artifacts": [{
                "name": "windows-candidate-1234-2", "expired": false
            }]}),
            evidence: json!({
                "run_id": 1234, "run_attempt": 2, "commit": COMMIT,
                "version": "0.0.3-rc.1", "sha256": digest
            }),
            zip: ZIP.to_vec(),
            sidecar: format!("{digest}  {ARCHIVE}\n"),
            allow_download: true,
            allow_attestation: true,
            invocation: INVOCATION,
            certified_invocation: INVOCATION,
        }
    }

    fn call(&self, args: &[&str]) -> Result<Vec<u8>, Error> {
        match args {
            ["api", endpoint] => {
                let value = match endpoint.strip_prefix("repos/Miraius-LLC/azami/") {
                    Some("git/ref/tags/v0.0.3-rc.1") => &self.reference,
                    Some(endpoint) if endpoint == format!("git/tags/{TAG_SHA}") => &self.tag,
                    Some("actions/runs/1234/attempts/2") => &self.run,
                    Some("actions/runs/1234/attempts/2/jobs?per_page=100") => &self.jobs,
                    Some("actions/runs/1234/artifacts?name=windows-candidate-1234-2") => {
                        &self.artifacts
                    }
                    _ => panic!("unexpected API endpoint: {endpoint}"),
                };
                Ok(serde_json::to_vec(value)?)
            }
            [
                "run",
                "download",
                "1234",
                "--repo",
                REPO,
                "--name",
                "windows-candidate-1234-2",
                "--dir",
                directory,
            ] => {
                if !self.allow_download {
                    return Err(Error::GitHub(
                        "requested attempt artifact unavailable".into(),
                    ));
                }
                let directory = Path::new(directory);
                fs::write(directory.join(ARCHIVE), &self.zip)?;
                fs::write(directory.join(format!("{ARCHIVE}.sha256")), &self.sidecar)?;
                fs::write(
                    directory.join(EVIDENCE),
                    serde_json::to_vec(&self.evidence)?,
                )?;
                Ok(Vec::new())
            }
            [
                "attestation",
                "verify",
                path,
                "--repo",
                REPO,
                "--signer-workflow",
                workflow,
                "--source-digest",
                COMMIT,
                "--format",
                "json",
            ] => {
                assert_eq!(*workflow, format!("{REPO}/{WORKFLOW}"));
                assert_eq!(Path::new(path).file_name().unwrap(), ARCHIVE);
                assert_eq!(fs::read(path)?, self.zip);
                if !self.allow_attestation {
                    return Err(Error::GitHub("candidate provenance does not match".into()));
                }
                Ok(serde_json::to_vec(&json!([{"verificationResult": {
                    "signature": {"certificate": {"runInvocationURI": self.certified_invocation}},
                    "statement": {"predicate": {"runDetails": {
                        "metadata": {"invocationId": self.invocation}
                    }}}
                }}]))?)
            }
            _ => panic!("unexpected gh arguments: {args:?}"),
        }
    }

    fn prepare(&self, output: &Path) -> Result<(), Error> {
        prepare(TAG, COMMIT, output, |args| self.call(args))
    }

    fn rejected(&self, reason: &str) {
        let root = tempfile::tempdir().unwrap();
        let output = root.path().join("verified");
        let result = self.prepare(&output);
        assert!(result.unwrap_err().to_string().contains(reason), "{reason}");
        assert!(!output.exists());
    }
}

#[test]
fn stages_only_the_approved_zip_and_sidecar_unchanged() {
    let fixture = Fixture::new();
    let root = tempfile::tempdir().unwrap();
    let output = root.path().join("verified");
    fixture.prepare(&output).unwrap();
    assert_eq!(fs::read_dir(&output).unwrap().count(), 2);
    assert_eq!(fs::read(output.join(ARCHIVE)).unwrap(), ZIP);
    assert_eq!(
        fs::read_to_string(output.join(format!("{ARCHIVE}.sha256"))).unwrap(),
        fixture.sidecar,
    );
}

#[test]
fn accepts_the_repository_qualified_workflow_path() {
    let mut fixture = Fixture::new();
    fixture.run["path"] = json!(format!("{REPO}/{WORKFLOW}@refs/heads/candidate"));
    let root = tempfile::tempdir().unwrap();
    fixture.prepare(&root.path().join("verified")).unwrap();
}

#[test]
fn rejects_lightweight_tags_other_commits_and_ambiguous_approval() {
    let mut fixture = Fixture::new();
    fixture.reference["object"]["type"] = json!("commit");
    fixture.rejected("exact annotated tag");
    let mut fixture = Fixture::new();
    fixture.tag["object"]["sha"] = json!(TAG_SHA);
    fixture.rejected("annotated tag commit");
    let mut fixture = Fixture::new();
    fixture.tag["message"] = json!(format!(
        "{}\nWindows-Candidate-Attempt: 3",
        fixture.tag["message"].as_str().unwrap()
    ));
    fixture.rejected("Duplicate tag annotation field Windows-Candidate-Attempt");
    let mut fixture = Fixture::new();
    fixture.tag["message"] = json!("Windows-Candidate-Run: 1234");
    fixture.rejected("Missing tag annotation field Windows-Candidate-Attempt");
}

#[test]
fn each_annotation_field_reports_missing_duplicate_and_invalid_lines() {
    let fixture = Fixture::new();
    let message = fixture.tag["message"].as_str().unwrap();
    for (key, form, invalid) in [
        (
            "Windows-Candidate-Run",
            "<positive decimal integer without leading zeros>",
            "0",
        ),
        (
            "Windows-Candidate-Attempt",
            "<positive decimal integer without leading zeros>",
            "01",
        ),
        (
            "Windows-Candidate-SHA256",
            "<64 lowercase hexadecimal digits>",
            "NOT-A-DIGEST",
        ),
    ] {
        let line = message.lines().find(|line| line.starts_with(key)).unwrap();
        let without = message.replace(line, "");
        for (kind, annotation) in [
            ("Missing", without.clone()),
            ("Duplicate", format!("{message}\n{line}")),
            ("Invalid", format!("{without}\n{key}: {invalid}")),
            ("Invalid", format!("{without}\n{key} {invalid}")),
        ] {
            let error = check_annotation(&annotation).unwrap_err().to_string();
            assert!(
                error.contains(&format!("{kind} tag annotation field {key}")),
                "{error}"
            );
            assert!(
                error.contains(&format!("Expected `{key}: {form}`")),
                "{error}"
            );
            assert!(
                error.contains("docs/release-candidates.md#prepare-before-tagging"),
                "{error}"
            );
        }
    }
}

#[test]
fn refuses_mismatched_candidate_run_metadata() {
    for (key, value, reason) in [
        ("id", json!(99), "candidate run ID"),
        ("run_attempt", json!(3), "candidate run attempt"),
        ("head_sha", json!(TAG_SHA), "candidate run commit"),
        (
            "path",
            json!(".github/workflows/other.yml"),
            "candidate workflow",
        ),
        ("event", json!("pull_request"), "dispatch event"),
        (
            "repository",
            json!({"full_name": "fork/repo"}),
            "candidate repository",
        ),
        ("head_repository", Value::Null, "candidate repository"),
        (
            "conclusion",
            json!("failure"),
            "candidate run did not succeed",
        ),
    ] {
        let mut fixture = Fixture::new();
        fixture.run[key] = value;
        fixture.rejected(reason);
    }
}

#[test]
fn requires_all_four_successful_jobs_in_the_approved_attempt() {
    for index in 0..JOBS.len() {
        let mut fixture = Fixture::new();
        fixture.jobs["jobs"][index]["conclusion"] = json!("skipped");
        fixture.rejected("candidate job did not succeed");
    }
    for (key, value, reason) in [
        ("run_id", json!(2), "candidate job run ID"),
        ("run_attempt", json!(1), "candidate job run attempt"),
        ("head_sha", json!(TAG_SHA), "candidate job commit"),
        ("name", json!("unknown job"), "all three checks"),
    ] {
        let mut fixture = Fixture::new();
        fixture.jobs["jobs"][2][key] = value;
        fixture.rejected(reason);
    }
    let mut fixture = Fixture::new();
    fixture.jobs["jobs"].as_array_mut().unwrap().remove(2);
    fixture.rejected("all three checks");

    let mut fixture = Fixture::new();
    fixture.jobs["jobs"][2]["conclusion"] = json!("failure");
    fixture.rejected("candidate job did not succeed");
}

#[test]
fn refuses_artifact_identity_byte_checksum_and_provenance_mismatches() {
    for (key, value, reason) in [
        ("run_id", json!(99), "artifact run ID"),
        ("run_attempt", json!(1), "artifact run attempt"),
        ("commit", json!(TAG_SHA), "artifact commit"),
        ("version", json!("0.0.3"), "artifact version"),
        ("sha256", json!(TAG_SHA), "artifact evidence digest"),
    ] {
        let mut fixture = Fixture::new();
        fixture.evidence[key] = value;
        fixture.rejected(reason);
    }
    let mut fixture = Fixture::new();
    fixture.zip.push(0);
    fixture.rejected("ZIP digest differs");
    let mut fixture = Fixture::new();
    fixture.sidecar = format!(
        "{}  ../{ARCHIVE}\n",
        fixture.evidence["sha256"].as_str().unwrap()
    );
    fixture.rejected("ZIP checksum sidecar");
    let mut fixture = Fixture::new();
    fixture.allow_download = false;
    fixture.rejected("requested attempt artifact unavailable");
    let mut fixture = Fixture::new();
    fixture.allow_attestation = false;
    fixture.rejected("candidate provenance does not match");
}

#[test]
fn rejects_missing_duplicate_and_expired_attempt_artifacts() {
    let artifact = json!({"name": "windows-candidate-1234-2", "expired": false});
    for entries in [
        vec![],
        vec![artifact.clone(), artifact],
        vec![json!({"name": "windows-candidate-1234-2", "expired": true})],
        vec![json!({"name": "windows-candidate-1234-1", "expired": false})],
    ] {
        let mut fixture = Fixture::new();
        fixture.artifacts = json!({"total_count": entries.len(), "artifacts": entries});
        fixture.rejected("one retained artifact");
    }
}

#[test]
fn attested_bytes_must_come_from_the_approved_invocation() {
    for invocation in [
        "https://github.com/Miraius-LLC/azami/actions/runs/1234/attempts/1",
        "https://github.com/Miraius-LLC/azami/actions/runs/5678/attempts/2",
        "",
    ] {
        let mut fixture = Fixture::new();
        fixture.invocation = invocation;
        fixture.rejected("no verified provenance from the approved run and attempt");
        let mut fixture = Fixture::new();
        fixture.certified_invocation = invocation;
        fixture.rejected("no verified provenance from the approved run and attempt");
    }
}
