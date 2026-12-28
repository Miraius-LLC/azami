#[cfg(unix)]
#[path = "support/git.rs"]
mod git_test_support;

#[cfg(unix)]
mod unix {
    use super::git_test_support;
    use std::fs;
    use std::io::Write;
    use std::path::Path;
    use std::process::{Command, Output, Stdio};

    use git_test_support::isolated_command;

    fn git(root: &Path, args: &[&str]) -> String {
        let output = isolated_command("git")
            .current_dir(root)
            .args(["-c", "core.hooksPath=/dev/null"])
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().into()
    }

    fn init_checkout(root: &Path) {
        git(root, &["init", "-q", "-b", "main"]);
        git(root, &["config", "user.name", "Fixture"]);
        git(root, &["config", "user.email", "fixture@example.invalid"]);
        git(root, &["config", "commit.gpgsign", "false"]);
    }

    fn write_member(root: &Path) {
        fs::create_dir(root.join("app")).unwrap();
        fs::write(
            root.join("app/Cargo.toml"),
            "[package]\nname = \"azami\"\nversion.workspace = true\n",
        )
        .unwrap();
    }

    fn snapshot(root: &Path, version: &str, locked: &str) -> String {
        fs::write(
            root.join("Cargo.toml"),
            format!(
                "[workspace]\nmembers = [\"app\"]\n[workspace.package]\nversion = \"{version}\"\n"
            ),
        )
        .unwrap();
        fs::write(
            root.join("Cargo.lock"),
            format!("version = 4\n[[package]]\nname = \"azami\"\nversion = \"{locked}\"\n"),
        )
        .unwrap();
        git(root, &["add", "Cargo.toml", "Cargo.lock", "app"]);
        git(root, &["commit", "-qm", "Release fixture"]);
        git(root, &["rev-parse", "HEAD"])
    }

    fn annotated_object(root: &Path, commit: &str, message: &str) -> String {
        // Write only an object in the disposable checkout, without installing a tag ref.
        let mut child = isolated_command("git")
            .current_dir(root)
            .args(["hash-object", "-t", "tag", "-w", "--stdin"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(child.stdin.take().unwrap(),
            "object {commit}\ntype commit\ntag v0.0.3\ntagger Fixture <fixture@example.invalid> 1 +0000\n\n{message}"
        ).unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap().trim().into()
    }

    fn pre_push(root: &Path, refs: &str) -> (Output, String) {
        let trace = root.join("trace");
        fs::write(&trace, "").unwrap();
        let mut path = vec![root.join("bin")];
        path.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
        let mut shell = isolated_command("sh");
        // Only the regression child supplies these, always pointing at its decoy.
        if std::env::var_os("AZAMI_GIT_ISOLATION_CHILD").is_some() {
            for (key, value) in std::env::vars_os() {
                if key.to_string_lossy().starts_with("GIT_") {
                    shell.env(key, value);
                }
            }
        }
        let mut child = shell
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../.config/lefthook/pre-push/check-release-version.sh"
            ))
            .current_dir(root)
            .env("PATH", std::env::join_paths(path).unwrap())
            .env("XTASK", env!("CARGO_BIN_EXE_xtask"))
            .env("TRACE", &trace)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(refs.as_bytes())
            .unwrap();
        (
            child.wait_with_output().unwrap(),
            fs::read_to_string(trace).unwrap(),
        )
    }

    #[test]
    fn pre_push_checks_release_tags_without_changing_branch_checks() {
        let temp = tempfile::Builder::new()
            .prefix("azami-release-version-")
            .tempdir()
            .unwrap();
        let root = temp.path();
        init_checkout(root);
        write_member(root);

        snapshot(root, "0.1.0", "0.1.0");
        let release = snapshot(root, "0.0.1", "0.0.1");
        git(root, &["tag", "-am", "Release", "v0.0.1", &release]);
        let annotated = git(root, &["rev-parse", "refs/tags/v0.0.1"]);
        let stale_lock = snapshot(root, "0.0.1", "0.1.0");
        snapshot(root, "0.2.0", "0.2.0");

        fs::create_dir(root.join("bin")).unwrap();
        let mise = root.join("bin/mise");
        super::executable_fixture::write_executable(
            &mise,
            "#!/bin/sh\nfor name in $(git rev-parse --local-env-vars); do eval \"present=\\${$name+x}\"; [ -z \"$present\" ] || exit 98; done\ncase \"$*\" in\n'run check:shared') printf 'shared\\n' >> \"$TRACE\" ;;\n'exec -- cargo run --quiet --locked --package xtask -- check-release-version '*) printf 'version\\n' >> \"$TRACE\"; shift 9; exec \"$XTASK\" \"$@\" ;;\n*) exit 99 ;;\nesac\n",
            0o755,
        );

        let zero = "0".repeat(release.len());
        let branch = format!("refs/heads/main {release} refs/heads/main {zero}\n");
        let tag = format!("refs/tags/v0.0.1 {annotated} refs/tags/v0.0.1 {zero}\n");
        let topic = format!("refs/heads/topic {release} refs/heads/topic {zero}\n");
        let (matched, trace) = pre_push(root, &format!("{branch}{tag}{topic}"));
        assert!(matched.status.success(), "{matched:?}");
        assert_eq!(trace, "version\nshared\n");

        let (tag_only, trace) = pre_push(root, &tag);
        assert!(tag_only.status.success(), "{tag_only:?}");
        assert_eq!(trace, "version\n");

        let mismatch = format!("refs/tags/v0.0.1 {annotated} refs/tags/v0.0.2 {zero}\n");
        let (rejected, trace) = pre_push(root, &format!("{branch}{mismatch}"));
        assert_eq!(rejected.status.code(), Some(1));
        let error = String::from_utf8_lossy(&rejected.stderr);
        assert!(
            error.contains("v0.0.2") && error.contains("Cargo.toml") && error.contains("0.0.1"),
            "{error}"
        );
        assert_eq!(trace, "version\n");

        let stale = format!("HEAD {stale_lock} refs/tags/v0.0.1 {zero}\n");
        let (rejected, trace) = pre_push(root, &stale);
        assert_eq!(rejected.status.code(), Some(1));
        let error = String::from_utf8_lossy(&rejected.stderr);
        assert!(
            error.contains("Cargo.lock") && error.contains("azami") && error.contains("0.1.0"),
            "{error}"
        );
        assert_eq!(trace, "version\n");

        let (branch_only, trace) = pre_push(root, &branch);
        assert!(branch_only.status.success(), "{branch_only:?}");
        assert_eq!(trace, "shared\n");

        fs::create_dir_all(root.join("xtask/release")).unwrap();
        let gate = "xtask/release/windows-verify-step.yml";
        fs::write(root.join(gate), "Windows gate fixture\n").unwrap();
        git(root, &["add", gate]);
        let release = snapshot(root, "0.0.3", "0.0.3");
        let message = format!(
            "Windows-Candidate-Run: 1234\nWindows-Candidate-Attempt: 2\nWindows-Candidate-SHA256: {}",
            "a".repeat(64)
        );
        for (object, expected) in [
            (release.clone(), Some("Expected an annotated release tag")),
            (
                annotated_object(root, &release, "Release notes"),
                Some("Missing tag annotation field Windows-Candidate-Run"),
            ),
            (annotated_object(root, &release, &message), None),
        ] {
            let refs = format!("refs/tags/v0.0.3 {object} refs/tags/v0.0.3 {zero}\n");
            let (result, trace) = pre_push(root, &refs);
            assert_eq!(trace, "version\n");
            if let Some(expected) = expected {
                assert!(!result.status.success(), "{result:?}");
                assert!(
                    String::from_utf8_lossy(&result.stderr).contains(expected),
                    "{result:?}"
                );
            } else {
                assert!(result.status.success(), "{result:?}");
            }
        }
    }

    #[test]
    fn inherited_git_environment_cannot_modify_another_repository() {
        if git_test_support::in_decoy(
            "unix::inherited_git_environment_cannot_modify_another_repository",
        ) {
            return;
        }
        pre_push_checks_release_tags_without_changing_branch_checks();
        let root = tempfile::tempdir().unwrap();
        init_checkout(root.path());
        write_member(root.path());
        let release = snapshot(root.path(), "0.0.1", "0.0.1");
        // Exercise production Git discovery directly, without a sanitizing hook.
        let output = Command::new(env!("CARGO_BIN_EXE_xtask"))
            .args(["require-release-version", "v0.0.1", &release])
            .current_dir(root.path())
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }

    #[test]
    fn publication_guard_rejects_development_and_inconsistent_commits() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        init_checkout(root);
        write_member(root);
        let run = |tag: &str, commit: &str| {
            isolated_command(env!("CARGO_BIN_EXE_xtask"))
                .args(["require-release-version", tag, commit])
                .current_dir(root)
                .output()
                .unwrap()
                .status
                .success()
        };
        let dev = snapshot(root, "0.0.3-dev", "0.0.3-dev");
        assert!(!run("v0.0.3-dev", &dev));
        assert!(!run("v0.0.3", &dev));
        let rc = snapshot(root, "0.0.3-rc.1", "0.0.3-rc.1");
        assert!(run("v0.0.3-rc.1", &rc));
        assert!(!run("v0.0.3-rc.2", &rc));
        let stale_rc = snapshot(root, "0.0.3-rc.1", "0.0.3-dev");
        assert!(!run("v0.0.3-rc.1", &stale_rc));
        let stable = snapshot(root, "0.0.3", "0.0.3");
        assert!(run("v0.0.3", &stable));
        assert!(!run("v0.0.4", &stable));
        let stale = snapshot(root, "0.0.3", "0.0.2");
        assert!(!run("v0.0.3", &stale));
        for content in ["version = 4\npackage = []\n", "not valid TOML"] {
            fs::write(root.join("Cargo.lock"), content).unwrap();
            git(root, &["add", "Cargo.lock"]);
            git(root, &["commit", "-qm", "Invalid lock fixture"]);
            assert!(!run("v0.0.3", "HEAD"));
        }
        git(root, &["rm", "Cargo.toml"]);
        git(root, &["commit", "-qm", "Missing manifest fixture"]);
        assert!(!run("v0.0.3", "HEAD"));
    }

    #[test]
    fn release_creation_is_gated_before_dist_host() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let workflow = fs::read_to_string(root.join(".github/workflows/release.yml")).unwrap();
        let guard = fs::read_to_string(root.join("xtask/release/guard-step.yml")).unwrap();
        let check = fs::read_to_string(root.join("xtask/release/check-step.yml")).unwrap();
        let check_position = workflow.find(&check).unwrap();
        assert!(workflow.find("      - name: Install dist\n").unwrap() < check_position);
        assert!(check_position < workflow.find("host --steps=create").unwrap());
        assert_eq!(workflow.matches(&check).count(), 1);
        assert!(!check.contains("if:"));
        assert!(!check.contains("continue-on-error"));
        assert!(
            check.contains("run: cargo run --quiet --locked --package xtask -- release-workflow\n")
        );
        let preflight =
            fs::read_to_string(root.join(".github/workflows/platform-check.yml")).unwrap();
        assert!(preflight.contains(&check));
        assert!(preflight.contains("https://github.com/axodotdev/cargo-dist/releases/download/v0.34.0/cargo-dist-installer.sh"));
        let position = workflow.find(&guard).unwrap();
        assert!(position < workflow.find("host --steps=create").unwrap());
        assert!(position < workflow.find("gh release create").unwrap());
        assert!(guard.contains("if: github.event_name == 'push'"));
        assert!(guard.contains("require-release-version"));
        let manifest: toml::Value =
            toml::from_str(&fs::read_to_string(root.join("Cargo.toml")).unwrap()).unwrap();
        assert_eq!(
            manifest["workspace"]["metadata"]["dist"]["allow-dirty"]
                .as_array()
                .unwrap(),
            &vec![toml::Value::String("ci".into())]
        );
        assert_eq!(
            manifest["workspace"]["metadata"]["dist"]["cargo-dist-version"].as_str(),
            Some("0.34.0")
        );
        assert_eq!(
            manifest["workspace"]["metadata"]["dist"]["pr-run-mode"].as_str(),
            Some("skip")
        );
        assert!(!workflow.lines().any(|line| line == "  pull_request:"));
        assert!(workflow.contains("needs.plan.result == 'success'"));
    }

    fn workflow_step(name: &str) -> String {
        let workflow = include_str!("../../.github/workflows/homebrew-bump.yml");
        let (_, step) = workflow
            .split_once(&format!("      - name: {name}\n"))
            .unwrap();
        let (_, script) = step.split_once("        run: |\n").unwrap();
        script
            .lines()
            .take_while(|line| line.is_empty() || line.starts_with("          "))
            .map(|line| line.trim_prefix("          "))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn workflow_command(root: &Path, step: &str) -> Command {
        // Reuse the built xtask and keep the workflow's Git push inside the fixture.
        let shell = format!(
            "cargo() {{ while [[ \"$1\" != -- ]]; do shift; done; shift; \"$XTASK\" \"$@\"; }}\n\
             git() {{ if [[ \"$1\" == push ]]; then touch push-requested; else command git \"$@\"; fi; }}\n\
             curl() {{ case \"${{!#}}\" in
               https://api.github.com/repos/Miraius-LLC/homebrew-tap)
                 [[ \"$*\" == *'Authorization: Bearer fixture-release-read'* ]] && cat tap.json ;;
               https://api.github.com/repos/Miraius-LLC/azami/releases/tags/v0.0.2)
                 [[ \"$*\" == *'Authorization: Bearer fixture-release-read'* ]] && cat release.json ;;
               https://github.com/Miraius-LLC/azami/releases/download/v0.0.2/azami-*.tar.xz.sha256)
                 local url=\"${{!#}}\"
                 [[ \"$*\" != *Authorization* ]] && cat \"${{url##*/}}\" ;;
               *) return 22 ;;
             esac; }}\n\
             ruby() {{ [[ \"$1\" == -c && -s \"$2\" ]]; }}\n{}",
            workflow_step(step)
        );
        let mut command = isolated_command("bash");
        command
            .current_dir(root)
            .args(["--noprofile", "--norc", "-eo", "pipefail", "-c", &shell])
            .env("XTASK", env!("CARGO_BIN_EXE_xtask"))
            .env("RUNNER_TEMP", root);
        command
    }

    #[test]
    fn homebrew_resolves_only_matching_stable_release_tags() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        init_checkout(root);
        write_member(root);
        let release = snapshot(root, "0.0.1", "0.0.1");
        git(root, &["tag", "-am", "Release", "v0.0.1", &release]);
        snapshot(root, "0.5.0", "0.5.0");
        let output_file = root.join("github-output");

        for (tag, plan_tag, success, publishes) in [
            ("v0.0.1", "v0.0.1", true, true),
            ("v0.0.1", "v0.0.2", false, false),
            ("v0.0.1-rc.1", "v0.0.1-rc.1", true, false),
            ("v0.0.1+build", "v0.0.1+build", true, false),
            ("v00.0.1", "v00.0.1", true, false),
            ("v0.0.2", "v0.0.2", false, false),
        ] {
            if tag != "v0.0.1" {
                git(root, &["tag", tag, &release]);
            }
            fs::write(&output_file, "").unwrap();
            let output = workflow_command(root, "Resolve stable release tag")
                .env("GITHUB_REF_NAME", tag)
                .env("GITHUB_OUTPUT", &output_file)
                .env(
                    "DIST_PLAN",
                    serde_json::json!({
                        "announcement_tag": plan_tag,
                        "announcement_is_prerelease": false,
                    })
                    .to_string(),
                )
                .output()
                .unwrap();
            assert_eq!(output.status.success(), success, "{tag}: {output:?}");
            let written = fs::read_to_string(&output_file).unwrap();
            if publishes {
                assert_eq!(written, format!("tag={tag}\nversion=0.0.1\n"));
            } else {
                assert!(written.is_empty(), "{tag}: {written}");
            }
        }
    }

    #[test]
    fn homebrew_formula_only_moves_forward() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir(root.join("source")).unwrap();
        let tap = root.join("tap");
        fs::create_dir(&tap).unwrap();
        init_checkout(&tap);
        fs::write(tap.join("README.md"), "# Tap\n").unwrap();
        git(&tap, &["add", "README.md"]);
        git(&tap, &["commit", "-qm", "Tap fixture"]);

        let formula_path = tap.join("Formula/azami.rb");
        let update = |version: &str| {
            fs::write(
                tap.join("azami.rb"),
                format!(
                    "class Azami < Formula\n  desc \"Coordinate coding agents in formations\"\n  version \"{version}\"\n  url \"https://github.com/Miraius-LLC/azami/releases/download/v{version}/azami.tar.xz\"\nend\n"
                ),
            )
            .unwrap();
            let output = workflow_command(&tap, "Publish azami formula")
                .env("RELEASE_TAG", format!("v{version}"))
                .env("RELEASE_VERSION", version)
                .output()
                .unwrap();
            assert!(output.status.success(), "{version}: {output:?}");
        };
        update("0.10.0");
        let published = git(&tap, &["rev-parse", "HEAD"]);
        let formula = fs::read_to_string(&formula_path).unwrap();
        assert!(tap.join("push-requested").is_file());
        fs::remove_file(tap.join("push-requested")).unwrap();

        update("0.9.0");
        update("0.10.0");
        assert_eq!(git(&tap, &["rev-parse", "HEAD"]), published);
        assert_eq!(fs::read_to_string(&formula_path).unwrap(), formula);
        assert!(!tap.join("push-requested").exists());
        assert!(formula.contains("desc \"Coordinate coding agents in formations\""));

        update("0.11.0");
        assert!(
            fs::read_to_string(&formula_path)
                .unwrap()
                .contains("v0.11.0")
        );
        assert!(tap.join("push-requested").is_file());
        fs::remove_file(tap.join("push-requested")).unwrap();

        let source_formula = concat!(
            "class Azami < Formula\n",
            "  url \"ssh://git@github.com/Miraius-LLC/azami.git\",\n",
            "      tag: \"v0.12.0\",\n",
            "      revision: \"0123456789abcdef0123456789abcdef01234567\"\n",
            "end\n"
        );
        fs::write(&formula_path, source_formula).unwrap();
        git(&tap, &["add", "Formula/azami.rb"]);
        git(&tap, &["commit", "-qm", "Newer source formula"]);
        let newer_source = git(&tap, &["rev-parse", "HEAD"]);

        update("0.11.0");
        assert_eq!(git(&tap, &["rev-parse", "HEAD"]), newer_source);
        assert_eq!(fs::read_to_string(&formula_path).unwrap(), source_formula);
        assert!(!tap.join("push-requested").exists());
    }

    fn publish_over_same_version_source(root: &Path, rendered: &str) {
        let tap = root.join("tap");
        fs::create_dir(root.join("source")).unwrap();
        fs::create_dir(&tap).unwrap();
        init_checkout(&tap);
        fs::create_dir(tap.join("Formula")).unwrap();
        let formula = tap.join("Formula/azami.rb");
        fs::write(&formula, "    tag: \"v0.0.2\",\n").unwrap();
        git(&tap, &["add", "Formula/azami.rb"]);
        git(&tap, &["commit", "-qm", "Source fixture"]);
        let publish = || {
            workflow_command(&tap, "Publish azami formula")
                .env("RUNNER_TEMP", root)
                .env("RELEASE_TAG", "v0.0.2")
                .env("RELEASE_VERSION", "0.0.2")
                .output()
                .unwrap()
        };
        let output = publish();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(fs::read_to_string(formula).unwrap(), rendered);
        assert!(tap.join("push-requested").is_file());
        fs::remove_file(tap.join("push-requested")).unwrap();

        let output = publish();
        assert!(output.status.success(), "{output:?}");
        assert!(!tap.join("push-requested").exists());
    }

    #[test]
    fn homebrew_formula_requires_public_assets_and_matching_checksums() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let download = "https://github.com/Miraius-LLC/azami/releases/download/v0.0.2";
        let mac = "azami-aarch64-apple-darwin.tar.xz";
        let linux = "azami-x86_64-unknown-linux-gnu.tar.xz";
        let mac_hash = "a".repeat(64);
        let linux_hash = "b".repeat(64);
        let asset = |name: &str, hash: &str| {
            serde_json::json!({
                "name": name,
                "browser_download_url": format!("{download}/{name}"),
                "state": "uploaded",
                "digest": format!("sha256:{hash}"),
            })
        };
        let release = |assets| {
            serde_json::json!({
                "tag_name": "v0.0.2",
                "published_at": "2026-01-01T00:00:00Z",
                "draft": false,
                "prerelease": false,
                "assets": assets,
            })
            .to_string()
        };
        let assets = vec![asset(mac, &mac_hash), asset(linux, &linux_hash)];
        let render = || {
            workflow_command(root, "Verify public assets and render formula")
                .env("GITHUB_TOKEN", "fixture-release-read")
                .env("GITHUB_REPOSITORY", "Miraius-LLC/azami")
                .env("RELEASE_TAG", "v0.0.2")
                .env("RELEASE_VERSION", "0.0.2")
                .output()
                .unwrap()
        };
        let formula = root.join("azami.rb");
        fs::write(
            root.join("tap.json"),
            r#"{"private":false,"default_branch":"main"}"#,
        )
        .unwrap();
        fs::write(root.join("release.json"), release(assets.clone())).unwrap();
        fs::write(
            root.join(format!("{mac}.sha256")),
            format!("{mac_hash}  {mac}\n"),
        )
        .unwrap();
        let linux_checksum = root.join(format!("{linux}.sha256"));
        fs::write(&linux_checksum, format!("{linux_hash} *{linux}\n")).unwrap();

        let output = render();
        assert!(output.status.success(), "{output:?}");
        let rendered = fs::read_to_string(&formula).unwrap();
        for (name, hash) in [(mac, &mac_hash), (linux, &linux_hash)] {
            assert!(rendered.contains(&format!("url \"{download}/{name}\"")));
            assert!(rendered.contains(&format!("sha256 \"{hash}\"")));
        }
        assert!(rendered.contains("bin.install \"azami\""));
        publish_over_same_version_source(root, &rendered);
        fs::remove_file(&formula).unwrap();

        fs::write(&linux_checksum, format!("{mac_hash}  {linux}\n")).unwrap();
        assert!(!render().status.success());
        assert!(!formula.exists());
        fs::write(&linux_checksum, format!("{linux_hash}  {linux}\n")).unwrap();
        fs::write(root.join("release.json"), release(vec![assets[0].clone()])).unwrap();
        assert!(!render().status.success());
        assert!(!formula.exists());
        fs::write(root.join("release.json"), release(assets)).unwrap();
        fs::write(
            root.join("tap.json"),
            r#"{"private":true,"default_branch":"main"}"#,
        )
        .unwrap();
        assert!(!render().status.success());
        assert!(!formula.exists());
    }
}

#[cfg(all(test, unix))]
#[path = "../../tests/support/executable.rs"]
mod executable_fixture;
