use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    path::Path,
    process::{Command, Output},
};

const COMMIT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const OTHER: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const TAG: &str = "v0.0.3-rc.1";
const STABLE: &str = "v0.0.3";
const ASSETS: [&str; 2] = [
    "azami-aarch64-apple-darwin.tar.xz",
    "azami-x86_64-unknown-linux-gnu.tar.xz",
];

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
}

fn write_json(path: &Path, data: Value) {
    fs::write(path, serde_json::to_vec(&data).unwrap()).unwrap();
}

fn read_json(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn digest(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        write!(&mut hex, "{byte:02x}").unwrap();
    }
    hex
}

fn shell_path(path: &Path) -> String {
    path.to_str().unwrap().replace('\\', "/")
}

struct Candidate {
    directory: tempfile::TempDir,
}

impl Candidate {
    fn new() -> Self {
        let candidate = Self {
            directory: tempfile::tempdir().unwrap(),
        };
        fs::create_dir(candidate.path().join("artifacts")).unwrap();
        for name in ASSETS {
            let archive = b"fixture archive";
            fs::write(candidate.path().join("artifacts").join(name), archive).unwrap();
            fs::write(
                candidate
                    .path()
                    .join("artifacts")
                    .join(format!("{name}.sha256")),
                format!("{}  {name}\n", digest(archive)),
            )
            .unwrap();
        }
        candidate.manifest(TAG, true);
        candidate.set_state(json!({"commit": COMMIT}));
        candidate
    }

    fn path(&self) -> &Path {
        self.directory.path()
    }

    fn manifest(&self, tag: &str, prerelease: bool) {
        write_json(
            &self.path().join("manifest.json"),
            json!({
                "announcement_tag": tag,
                "announcement_title": tag,
                "announcement_is_prerelease": prerelease,
                "publish_prereleases": false,
                "artifacts": {}
            }),
        );
    }

    fn state(&self) -> Value {
        read_json(&self.path().join("state.json"))
    }

    fn set_state(&self, state: Value) {
        write_json(&self.path().join("state.json"), state);
    }

    fn writes(&self) -> Vec<Value> {
        self.state()["calls"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|call| call[0] == "release")
            .cloned()
            .collect()
    }

    fn run(&self, script: &str, args: &[&str], overrides: &[(&str, &str)]) -> Output {
        // Keep both network and Git calls confined to the offline fixture.
        // The test executable handles behavior and the shell only forwards argv.
        let wrapper = r#"
fixture() {
    printf '%s\n' "$@" > "$RELEASE_FIXTURE/argv"
    "$RELEASE_FIXTURE_TEST" --exact fake_release_command > /dev/null &&
        cat "$RELEASE_FIXTURE/output"
}
gh() { fixture gh "$@"; }
git() { fixture git "$@"; }
. "$0"
"#;
        Command::new("sh")
            .args([
                "-c",
                wrapper,
                &shell_path(&root().join(".config/release").join(script)),
            ])
            .args(args)
            .env("RELEASE_FIXTURE", shell_path(self.path()))
            .env(
                "RELEASE_FIXTURE_TEST",
                shell_path(&env::current_exe().unwrap()),
            )
            .env("RELEASE_COMMIT", COMMIT)
            .env("RELEASE_TAG", TAG)
            .env("GITHUB_REPOSITORY", "fixture/azami")
            .envs(overrides.iter().copied())
            .output()
            .unwrap()
    }

    fn publish(&self, tag: &str) -> Output {
        self.run(
            "publish-candidate.sh",
            &[
                &shell_path(&self.path().join("manifest.json")),
                &shell_path(&self.path().join("artifacts")),
            ],
            &[("RELEASE_TAG", tag)],
        )
    }
}

#[test]
fn fake_release_command() {
    let Some(path) = env::var_os("RELEASE_FIXTURE") else {
        return;
    };
    let path = Path::new(&path);
    let args = fs::read_to_string(path.join("argv")).unwrap();
    let args: Vec<_> = args.lines().collect();
    let [command, args @ ..] = args.as_slice() else {
        panic!("fixture command missing")
    };
    let state_path = path.join("state.json");
    let mut state = read_json(&state_path);
    let (success, output) = match *command {
        "git" => {
            assert_eq!(args, ["rev-parse", "HEAD"]);
            (true, env::var("CHECKOUT_SHA").unwrap())
        }
        "gh" => {
            if state["calls"].is_null() {
                state["calls"] = json!([]);
            }
            state["calls"].as_array_mut().unwrap().push(json!(args));
            let result = fake_gh(args, &mut state);
            write_json(&state_path, state);
            result
        }
        _ => panic!("unexpected fixture command"),
    };
    fs::write(path.join("output"), format!("{output}\n")).unwrap();
    if !success {
        std::process::exit(1);
    }
}

fn fake_gh(args: &[&str], state: &mut Value) -> (bool, String) {
    let rendered = match args {
        ["api", rest @ ..] => {
            if state["api_error"] == true {
                return (false, String::new());
            }
            let endpoint = rest.iter().find(|arg| arg.starts_with("repos/")).unwrap();
            if endpoint.contains("/commits/") {
                state["commit"].as_str().unwrap().to_owned()
            } else if endpoint.ends_with("/latest") {
                "1".to_owned()
            } else if endpoint.ends_with("?per_page=100") {
                if state["release"].is_null() {
                    "[[]]".to_owned()
                } else {
                    json!([[state["release"]]]).to_string()
                }
            } else if endpoint.contains("/releases/tags/") {
                state["release"].to_string()
            } else {
                panic!("unexpected API endpoint: {endpoint}");
            }
        }
        ["release", "create", tag, rest @ ..] => {
            let prerelease = *tag == TAG;
            assert!(rest.contains(&"--verify-tag"));
            assert_eq!(rest.contains(&"--prerelease"), prerelease);
            assert_eq!(rest.contains(&"--latest=false"), prerelease);
            let files = &rest[rest.iter().position(|arg| *arg == "--notes-file").unwrap() + 2..];
            assert_eq!(files.is_empty(), prerelease);
            let assets: Vec<_> = files.iter().map(|file| asset(file)).collect();
            state["release"] = json!({
                "tag_name": tag, "prerelease": prerelease, "draft": false, "assets": assets
            });
            return (state["lost_create"].take() != true, String::new());
        }
        ["release", "upload", _, file] => {
            state["release"]["assets"]
                .as_array_mut()
                .unwrap()
                .push(asset(file));
            return (state["lost_upload"].take() != true, String::new());
        }
        ["release", "edit", STABLE, "--verify-tag", "--draft=false"] => {
            assert_eq!(state["release"]["draft"], true);
            state["release"]["draft"] = json!(false);
            String::new()
        }
        _ => panic!("unexpected release arguments: {args:?}"),
    };
    (true, rendered)
}

fn asset(file: &str) -> Value {
    let file = Path::new(file);
    json!({
        "name": file.file_name().unwrap().to_str().unwrap(),
        "state": "uploaded",
        "digest": format!("sha256:{}", digest(&fs::read(file).unwrap())),
    })
}

fn status(output: Output, success: bool) {
    assert_eq!(output.status.success(), success, "{output:?}");
}

#[test]
fn create_then_verified_noop() {
    let fixture = Candidate::new();
    status(fixture.publish(TAG), true);
    let mut state = fixture.state();
    state["calls"] = json!([]);
    fixture.set_state(state);
    status(fixture.publish(TAG), true);
    assert!(fixture.writes().is_empty());
}

#[test]
fn lost_responses_resume_missing_only() {
    let fixture = Candidate::new();
    for key in ["lost_create", "lost_upload"] {
        fixture.set_state(json!({"commit": COMMIT, key: true}));
        status(fixture.publish(TAG), false);
        let mut state = fixture.state();
        state["calls"] = json!([]);
        fixture.set_state(state);
        status(fixture.publish(TAG), true);
        let writes = fixture.writes();
        assert_eq!(writes.len(), if key == "lost_create" { 4 } else { 3 });
        assert!(writes.iter().all(|args| args[1] == "upload"));
    }
}

#[test]
fn conflicting_bytes_and_unknown_state_stop() {
    let fixture = Candidate::new();
    status(fixture.publish(TAG), true);
    let mut state = fixture.state();
    state["release"]["assets"][0]["digest"] = json!(format!("sha256:{OTHER}"));
    state["calls"] = json!([]);
    fixture.set_state(state.clone());
    status(fixture.publish(TAG), false);
    assert!(fixture.writes().is_empty());
    state["api_error"] = json!(true);
    fixture.set_state(state);
    status(fixture.publish(TAG), false);
    assert!(fixture.writes().is_empty());
}

#[test]
fn stable_retry_reuses_identical_assets_and_rejects_a_conflicting_windows_zip() {
    let fixture = Candidate::new();
    fixture.manifest(STABLE, false);
    let windows_zip = "azami-x86_64-pc-windows-msvc.zip";
    fs::write(
        fixture.path().join("artifacts").join(windows_zip),
        b"Windows ZIP",
    )
    .unwrap();
    status(fixture.publish(STABLE), true);
    assert_eq!(fixture.writes().len(), 1);

    let mut state = fixture.state();
    state["calls"] = json!([]);
    fixture.set_state(state.clone());
    status(fixture.publish(STABLE), true);
    assert!(fixture.writes().is_empty());

    let assets = state["release"]["assets"].as_array_mut().unwrap();
    assets.retain(|asset| asset["name"] != windows_zip);
    state["release"]["draft"] = json!(true);
    fixture.set_state(state);
    status(fixture.publish(STABLE), true);
    let writes = fixture.writes();
    assert_eq!(writes.len(), 2);
    assert_eq!(writes[0][1], "upload");
    assert!(writes[0][3].as_str().unwrap().ends_with(windows_zip));
    assert_eq!(writes[1][1], "edit");

    let mut state = fixture.state();
    state["calls"] = json!([]);
    let windows = state["release"]["assets"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|asset| asset["name"] == windows_zip)
        .unwrap();
    windows["digest"] = json!(format!("sha256:{OTHER}"));
    fixture.set_state(state);
    status(fixture.publish(STABLE), false);
    assert!(fixture.writes().is_empty());
}

#[test]
fn bad_classification_and_tag_revision_stop() {
    let fixture = Candidate::new();
    status(fixture.publish("v0.0.3-dev"), false);
    assert!(fixture.writes().is_empty());
    fixture.set_state(json!({"commit": OTHER}));
    status(fixture.publish(TAG), false);
    assert!(fixture.writes().is_empty());
}

#[test]
fn plan_and_stable_channel_configuration() {
    let fixture = Candidate::new();
    let manifest = shell_path(&fixture.path().join("manifest.json"));
    for prerelease in [true, false] {
        fixture.manifest(TAG, prerelease);
        status(
            fixture.run("check-plan.sh", &[&manifest, TAG], &[]),
            prerelease,
        );
    }
    fixture.manifest(STABLE, false);
    status(
        fixture.run("check-plan.sh", &[&manifest, STABLE], &[]),
        true,
    );
    let config = fs::read_to_string(root().join("Cargo.toml")).unwrap();
    for setting in [
        "installers = []",
        "publish-prereleases = false",
        "force-latest = false",
    ] {
        assert!(config.contains(setting), "{setting}");
    }
    let release = workflow("release");
    assert!(release.contains("!fromJson(needs.plan.outputs.val).announcement_is_prerelease"));
    assert!(release.contains("publish-candidate.sh dist-manifest.json artifacts"));
    assert!(workflow("homebrew-bump").contains("stable v-prefixed tag"));
}

#[test]
fn evidence_requires_all_three_successful_jobs_from_one_attempt_and_commit() {
    let fixture = Candidate::new();
    let evidence = fixture.path().join("evidence.json");
    let job_evidence = fixture.path().join("jobs.json");
    let run = json!({"id": 1234, "run_attempt": 2, "head_sha": COMMIT, "conclusion": "success",
        "status": "completed", "event": "workflow_dispatch", "path": ".github/workflows/platform-check.yml"});
    let jobs: Vec<_> = ["Linux (PostgreSQL 19)", "macOS", "Windows MSVC"]
        .into_iter()
        .map(|name| {
            json!({"name": name, "run_id": 1234, "run_attempt": 2, "head_sha": COMMIT,
            "conclusion": "success", "status": "completed"})
        })
        .collect();
    let check = |success, selected_jobs: &[Value], selected_run: &Value| {
        write_json(&evidence, selected_run.clone());
        write_json(&job_evidence, json!({"jobs": selected_jobs}));
        status(
            fixture.run(
                "check-evidence.sh",
                &[COMMIT, &shell_path(&evidence), &shell_path(&job_evidence)],
                &[],
            ),
            success,
        );
    };
    check(true, &jobs, &run);
    for (key, value) in [
        ("head_sha", OTHER),
        ("conclusion", "failure"),
        ("event", "push"),
        ("status", "in_progress"),
        ("path", ".github/workflows/release.yml"),
    ] {
        let mut wrong = run.clone();
        wrong[key] = json!(value);
        check(false, &jobs, &wrong);
    }
    for index in 0..jobs.len() {
        let mut missing = jobs.clone();
        missing.remove(index);
        check(false, &missing, &run);
        for (key, value) in [
            ("conclusion", json!("failure")),
            ("conclusion", json!("skipped")),
            ("status", json!("in_progress")),
            ("run_id", json!(42)),
            ("run_attempt", json!(1)),
            ("head_sha", json!(OTHER)),
        ] {
            let mut wrong = jobs.clone();
            wrong[index][key] = value;
            check(false, &wrong, &run);
        }
    }
    let mut duplicate = jobs.clone();
    duplicate.push(jobs[0].clone());
    check(false, &duplicate, &run);

    let mut with_package = jobs;
    with_package.push(json!({
        "name": "Windows candidate ZIP", "run_id": 1234, "run_attempt": 2,
        "head_sha": COMMIT, "conclusion": "skipped", "status": "completed"
    }));
    check(true, &with_package, &run);
    with_package[3]["conclusion"] = json!("success");
    check(true, &with_package, &run);
    with_package[3]["run_attempt"] = json!(1);
    check(false, &with_package, &run);
    with_package[3]["run_attempt"] = json!(2);
    with_package[3]["conclusion"] = json!("failure");
    check(false, &with_package, &run);

    status(
        fixture.run("check-evidence.sh", &[COMMIT, &shell_path(&evidence)], &[]),
        false,
    );
}

#[test]
fn checkout_revision_mismatch_is_rejected() {
    let fixture = Candidate::new();
    for (head, expected, checkout) in [
        (COMMIT, COMMIT, COMMIT),
        (OTHER, COMMIT, COMMIT),
        (COMMIT, "", COMMIT),
        (COMMIT, COMMIT, OTHER),
    ] {
        status(
            fixture.run(
                "check-revision.sh",
                &[],
                &[
                    ("GITHUB_SHA", head),
                    ("EXPECTED_COMMIT", expected),
                    ("CHECKOUT_SHA", checkout),
                ],
            ),
            head == expected && expected == checkout,
        );
    }
}

#[test]
fn windows_notice_exception_requires_the_reviewed_crate_and_version() {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("licenses.json");
    let entry = |name, version, source: Value| {
        json!({
            "id": "MIT",
            "source_path": source,
            "used_by": [{"crate": {"name": name, "version": version}}]
        })
    };
    let reviewed = entry("windows-permissions", "0.2.4", Value::Null);
    let attributed = entry("another-crate", "1.0.0", json!("LICENSE"));
    for (licenses, success) in [
        (vec![reviewed.clone(), attributed.clone()], true),
        (
            vec![entry("windows-permissions", "0.2.5", json!("LICENSE"))],
            false,
        ),
        (
            vec![reviewed, entry("another-crate", "1.0.0", Value::Null)],
            false,
        ),
        (vec![attributed], false),
    ] {
        write_json(&input, json!({"licenses": licenses}));
        status(
            Command::new("jq")
                .current_dir(root())
                .args(["-e", "-f", ".config/third-party-notices/check-mit.jq"])
                .arg(&input)
                .output()
                .unwrap(),
            success,
        );
    }
}

#[test]
fn metadata_and_checksum_fail_before_writes() {
    let fixture = Candidate::new();
    status(fixture.publish(TAG), true);
    let state = fixture.state();
    let mut wrong = state.clone();
    wrong["release"]["prerelease"] = json!(false);
    wrong["calls"] = json!([]);
    fixture.set_state(wrong);
    status(fixture.publish(TAG), false);
    assert!(fixture.writes().is_empty());
    let mut valid = state;
    valid["calls"] = json!([]);
    fixture.set_state(valid);
    fs::write(fixture.path().join("artifacts").join(ASSETS[0]), "corrupt").unwrap();
    status(fixture.publish(TAG), false);
    assert_eq!(fixture.state()["calls"], json!([]));
}

fn workflow(name: &str) -> String {
    fs::read_to_string(root().join(".github/workflows").join(format!("{name}.yml"))).unwrap()
}

#[test]
fn image_entry_gates() {
    let check = workflow("server-image-check");
    let publish = workflow("server-image-publish");
    assert!(check.contains("'!v*-*'"));
    assert!(check.contains("!contains(inputs.tag || github.ref_name, '-')"));
    assert!(publish.contains("!contains(inputs.tag, '-')"));
    for tag in [TAG, "v0.0.3-dev", STABLE] {
        assert_eq!(!tag.contains('-'), tag == STABLE);
    }
    assert!(publish.contains("docker push \"$reference\""));
}
