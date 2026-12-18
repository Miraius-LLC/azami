#[path = "../build_identity.rs"]
mod identity;

use git_test_support::isolated_command;
use std::{fs, path::Path};

fn git(root: &Path, args: &[&str]) -> String {
    let output = isolated_command("git")
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(root)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().into()
}

#[test]
fn explicit_metadata_never_infers_missing_clean_state() {
    let sha = "a".repeat(40);
    assert_eq!(
        identity::overrides(Some(&sha), None).unwrap(),
        Some((sha.clone(), "unknown".into()))
    );
    assert_eq!(
        identity::overrides(None, Some("clean")).unwrap(),
        Some(("unknown".into(), "unknown".into()))
    );
    assert_eq!(
        identity::overrides(Some(&sha), Some("clean")).unwrap(),
        Some((sha.clone(), "clean".into()))
    );
    assert!(identity::overrides(Some("not-a-commit"), None).is_err());
    assert!(identity::overrides(Some(&sha), Some("not-a-state")).is_err());
}

#[test]
fn git_free_and_nested_archives_are_unknown() {
    let temp = tempfile::tempdir().unwrap();
    assert_eq!(
        identity::discover(temp.path()),
        ("unknown".into(), "unknown".into())
    );
    git(temp.path(), &["init", "-q"]);
    fs::create_dir(temp.path().join("archive")).unwrap();
    assert_eq!(
        identity::discover(&temp.path().join("archive")),
        ("unknown".into(), "unknown".into())
    );
}

#[test]
fn concrete_watches_refresh_identity_and_leave_unchanged_builds_fresh() {
    fixture("ordinary");
}

#[test]
fn index_only_change_refreshes_identity() {
    fixture("index");
}

#[test]
fn removing_linked_git_file_refreshes_identity() {
    fixture("git-file");
}

#[test]
fn shared_target_a_b_a_refreshes_identity() {
    fixture("shared");
}

fn fixture(scenario: &str) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::create_dir(root.join("apps")).unwrap();
    let brand_asset = root.join("assets/brand/logo.svg");
    fs::create_dir_all(brand_asset.parent().unwrap()).unwrap();
    fs::write(&brand_asset, "<svg/>\n").unwrap();
    fs::write(root.join(".gitignore"), "/target\n").unwrap();
    fs::write(root.join("Cargo.toml"), "[package]\nname='identity-fixture'\nversion='0.0.3-dev'\nedition='2024'\n[workspace]\n[[bin]]\nname='identity-fixture'\npath='apps/main.rs'\n[dependencies]\nidentity-lib={path='packages/identity'}\n").unwrap();
    let source = "fn main(){println!(\"{}\", identity_lib::DISPLAY_VERSION);}\n";
    fs::write(root.join("apps/main.rs"), source).unwrap();
    fs::create_dir_all(root.join("packages/identity/src")).unwrap();
    fs::write(root.join("packages/identity/Cargo.toml"), "[package]\nname='identity-lib'\nversion='0.0.3-dev'\nedition='2024'\n[build-dependencies]\nthiserror='2'\n").unwrap();
    fs::write(
        root.join("packages/identity/src/lib.rs"),
        "include!(concat!(env!(\"OUT_DIR\"), \"/identity.rs\"));\n",
    )
    .unwrap();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("build_identity.rs"),
        root.join("packages/identity/identity.rs"),
    )
    .unwrap();
    fs::write(root.join("packages/identity/build.rs"), r#"
mod identity;
fn main() {
    for (key, _) in std::env::vars_os() {
        let key = key.to_string_lossy();
        assert!(!key.starts_with("GIT_") || matches!(key.as_ref(), "GIT_CONFIG_GLOBAL" | "GIT_CONFIG_NOSYSTEM"), "fixture build inherited Git environment");
    }
    identity::generate(
        std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap()).parent().unwrap().parent().unwrap(),
        &std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("identity.rs"),
        env!("CARGO_PKG_VERSION"),
    ).unwrap();
}
"#).unwrap();
    git(root, &["init", "-q"]);
    let build = |dir: &Path| {
        let output = isolated_command(env!("CARGO"))
            .args(["build", "--offline", "--message-format=json"])
            .current_dir(dir)
            .env("CARGO_TARGET_DIR", root.join("target"))
            .env_remove("AZAMI_BUILD_COMMIT")
            .env_remove("AZAMI_BUILD_SOURCE_STATE")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let artifact = String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
            .find(|value| {
                value["reason"] == "compiler-artifact"
                    && value["target"]["name"] == "identity-fixture"
            })
            .unwrap();
        let fresh = artifact["fresh"].as_bool().unwrap();
        let executable = artifact["executable"].as_str().unwrap();
        let output = isolated_command(executable).output().unwrap();
        (fresh, String::from_utf8(output.stdout).unwrap())
    };
    assert!(
        isolated_command(env!("CARGO"))
            .args(["generate-lockfile", "--offline"])
            .current_dir(root)
            .status()
            .unwrap()
            .success()
    );
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "Fixture"]);
    if scenario == "shared" {
        let b_root = root.join("checkout-b");
        git(
            root,
            &["clone", "--quiet", "--no-hardlinks", ".", "checkout-b"],
        );
        git(&b_root, &["commit", "--allow-empty", "-qm", "Checkout B"]);
        let a = git(root, &["rev-parse", "HEAD"]);
        let b = git(&b_root, &["rev-parse", "HEAD"]);
        assert!(build(root).1.contains(&a));
        assert!(
            build(&b_root).1.contains(&b),
            "checkout B must not reuse A identity"
        );
        assert!(
            build(root).1.contains(&a),
            "A/B/A must restore checkout A identity"
        );
        assert!(build(root).0);
        return;
    }
    assert!(build(root).1.contains("source clean"));
    assert!(build(root).0);
    if scenario == "index" {
        git(root, &["update-index", "--force-remove", "apps/main.rs"]);
        assert_eq!(
            fs::read_to_string(root.join("apps/main.rs")).unwrap(),
            source
        );
        assert!(
            build(root).1.contains("source dirty"),
            "index-only deletion must refresh clean state"
        );
        assert!(build(root).0);
        git(root, &["add", "apps/main.rs"]);
        assert!(build(root).1.contains("source clean"));
        assert!(build(root).0);
        return;
    }
    git(root, &["commit", "--allow-empty", "-qm", "Commit only"]);
    let (fresh, display) = build(root);
    assert!(!fresh);
    assert!(display.contains(&git(root, &["rev-parse", "HEAD"])));
    assert!(build(root).0);
    fs::write(root.join("apps/main.rs"), format!("{source}// edit\n")).unwrap();
    assert!(build(root).1.contains("source dirty"));
    fs::write(root.join("apps/main.rs"), source).unwrap();
    assert!(build(root).1.contains("source clean"));
    fs::write(root.join("apps/untracked.rs"), "// input\n").unwrap();
    assert!(build(root).1.contains("source dirty"));
    fs::remove_file(root.join("apps/untracked.rs")).unwrap();
    assert!(build(root).1.contains("source clean"));

    if scenario == "ordinary" {
        fs::write(&brand_asset, "<svg><title>Edited</title></svg>\n").unwrap();
        assert!(build(root).1.contains("source dirty"), "brand asset edit");
        fs::write(&brand_asset, "<svg/>\n").unwrap();
        assert!(build(root).1.contains("source clean"), "brand asset revert");
    }
    fs::write(root.join("README.md"), "Documentation only.\n").unwrap();
    assert!(build(root).0);
    let linked = temp.path().join("linked");
    git(
        root,
        &[
            "worktree",
            "add",
            "--detach",
            linked.to_str().unwrap(),
            "HEAD",
        ],
    );
    assert!(build(&linked).1.contains("source clean"));
    assert!(build(&linked).0);
    if scenario == "git-file" {
        fs::remove_file(linked.join(".git")).unwrap();
        assert!(
            build(&linked).1.contains("commit unknown; source unknown"),
            "removing only .git must invalidate identity"
        );
        assert!(build(&linked).0);
        return;
    }
    fs::write(linked.join("apps/linked-only.rs"), "// linked input\n").unwrap();
    assert!(build(&linked).1.contains("source dirty"));
    assert_eq!(identity::discover(root).1, "clean");
    fs::remove_file(linked.join("apps/linked-only.rs")).unwrap();
    assert!(build(&linked).1.contains("source clean"));
    // A Git-free archive supports ordinary Cargo builds without metadata injection.
    fs::remove_file(linked.join(".git")).unwrap();
    assert!(build(&linked).1.contains("commit unknown; source unknown"));
    assert!(build(root).1.contains("source clean"));
    assert!(build(root).0);
}

#[test]
fn stable_display_has_no_metadata_suffix() {
    let temp = tempfile::tempdir().unwrap();
    let output = temp.path().join("identity.rs");
    identity::generate(temp.path(), &output, "0.0.3").unwrap();
    assert!(
        fs::read_to_string(output)
            .unwrap()
            .contains("pub const DISPLAY_VERSION: &str = \"0.0.3\";")
    );
}

#[path = "../../../xtask/tests/support/git.rs"]
mod git_test_support;

#[test]
fn inherited_git_environment_cannot_modify_another_repository() {
    if git_test_support::in_decoy("inherited_git_environment_cannot_modify_another_repository") {
        return;
    }
    fixture("ordinary");
    git_free_and_nested_archives_are_unknown();
    let root = tempfile::tempdir().unwrap();
    git(root.path(), &["init", "-q"]);
    git(
        root.path(),
        &["commit", "--allow-empty", "-qm", "Own identity"],
    );
    assert_eq!(
        identity::discover(root.path()),
        (git(root.path(), &["rev-parse", "HEAD"]), "clean".into())
    );
}
