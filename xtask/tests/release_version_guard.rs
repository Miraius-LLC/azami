#[cfg(unix)]
mod unix {
    use std::fs;
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use std::process::{Command, Output, Stdio};

    fn isolated_command(program: &str) -> Command {
        let mut command = Command::new(program);
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("GIT_") {
                command.env_remove(key);
            }
        }
        command
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1");
        command
    }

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

    fn pre_push(root: &Path, refs: &str) -> (Output, String) {
        let trace = root.join("trace");
        fs::write(&trace, "").unwrap();
        let mut path = vec![root.join("bin")];
        path.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
        let mut child = isolated_command("sh")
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
        fs::write(
            &mise,
            "#!/bin/sh\ncase \"$*\" in\n'run check:shared') printf 'shared\\n' >> \"$TRACE\" ;;\n'exec -- cargo run --quiet --locked --package xtask -- check-release-version '*) printf 'version\\n' >> \"$TRACE\"; shift 9; exec \"$XTASK\" \"$@\" ;;\n*) exit 99 ;;\nesac\n",
        )
        .unwrap();
        fs::set_permissions(&mise, fs::Permissions::from_mode(0o755)).unwrap();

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
            .map(|line| line.strip_prefix("          ").unwrap_or(line))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn workflow_command(root: &Path, step: &str) -> Command {
        // Reuse the built xtask and keep the workflow's Git push inside the fixture.
        let shell = format!(
            "cargo() {{ while [[ \"$1\" != -- ]]; do shift; done; shift; \"$XTASK\" \"$@\"; }}\n\
             git() {{ if [[ \"$1\" == push ]]; then touch push-requested; else command git \"$@\"; fi; }}\n{}",
            workflow_step(step)
        );
        let mut command = isolated_command("bash");
        command
            .current_dir(root)
            .args(["--noprofile", "--norc", "-eo", "pipefail", "-c", &shell])
            .env("XTASK", env!("CARGO_BIN_EXE_xtask"));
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

        for (tag, expected) in [
            ("v0.0.1", true),
            ("v0.0.1-rc.1", false),
            ("v0.0.1+build", false),
            ("v00.0.1", false),
            ("v0.0.2", false),
        ] {
            if !expected {
                git(root, &["tag", tag, &release]);
            }
            fs::write(&output_file, "").unwrap();
            let output = workflow_command(root, "Resolve release tag")
                .env("GITHUB_REF_NAME", tag)
                .env("GITHUB_OUTPUT", &output_file)
                .output()
                .unwrap();
            assert_eq!(output.status.success(), expected, "{tag}: {output:?}");
            let written = fs::read_to_string(&output_file).unwrap();
            if expected {
                assert_eq!(
                    written,
                    format!("tag={tag}\nversion=0.0.1\nrevision={release}\n")
                );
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

        let update = |version: &str| {
            let output = workflow_command(&tap, "Update azami formula")
                .env("RELEASE_TAG", format!("v{version}"))
                .env("RELEASE_VERSION", version)
                .env(
                    "RELEASE_REVISION",
                    "0123456789012345678901234567890123456789",
                )
                .output()
                .unwrap();
            assert!(output.status.success(), "{version}: {output:?}");
        };
        update("0.10.0");
        let published = git(&tap, &["rev-parse", "HEAD"]);
        let formula_path = tap.join("Formula/azami.rb");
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
            fs::read_to_string(formula_path)
                .unwrap()
                .contains("v0.11.0")
        );
        assert!(tap.join("push-requested").is_file());
    }
}
