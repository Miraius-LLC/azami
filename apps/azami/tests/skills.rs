//! Skill commands must never rely on the developer's provider directories.
#[path = "support/skill_discovery.rs"]
mod skill_discovery;

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

fn snapshot(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    let mut paths = BTreeMap::new();
    for entry in fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        let bytes = if path.is_dir() {
            paths.extend(snapshot(&path));
            None
        } else {
            Some(fs::read(&path).unwrap())
        };
        paths.insert(path, bytes);
    }
    paths
}
fn isolated_home(root: &Path) -> PathBuf {
    skill_discovery::isolate_skill_discovery(root);
    let home = root.join("home");
    fs::create_dir(&home).unwrap();
    home
}

fn run(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_azami"))
        .env_clear()
        .env("HOME", root)
        .env("USERPROFILE", root)
        .env("PATH", "")
        .env("LANG", "en_US.UTF-8")
        .current_dir(root)
        .args(args)
        .output()
        .unwrap()
}
#[test]
fn isolated_cli_lifecycle_and_offline_display() {
    let temp = tempfile::tempdir().unwrap();
    let home = isolated_home(temp.path());
    let root = home.as_path();
    let shown = run(root, &["skills", "read", "member"]);
    assert!(shown.status.success(), "{:?}", shown);
    let body = String::from_utf8(shown.stdout).unwrap();
    assert!(body.starts_with("# Work on an Azami Task\n"));
    let both = run(root, &["--lang", "ja", "skills", "read"]);
    assert!(both.status.success(), "{both:?}");
    let both = String::from_utf8(both.stdout).unwrap();
    let (introduction, bodies) = both.split_once('\n').unwrap();
    assert_eq!(
        introduction,
        "コーディネーター（チームの調整役）は coordinator、メンバーは member を選んでください。"
    );
    assert_eq!(
        bodies,
        concat!(
            include_str!("../../cli/assets/skills/azami-coordinator/SKILL.md"),
            include_str!("../../cli/assets/skills/azami-member/SKILL.md")
        )
    );
    for (language, heading) in [("en", "For agents"), ("ja", "エージェントの方へ")] {
        for flag in ["-h", "--help"] {
            let help = run(root, &["--lang", language, flag]);
            assert!(help.status.success(), "{help:?}");
            let help = String::from_utf8(help.stdout).unwrap();
            let (_, footer) = help.rsplit_once(heading).unwrap();
            assert_eq!(footer.trim().lines().count(), 4, "{footer}");
            for command in [
                "azami skills read coordinator",
                "azami skills read member",
                "azami member show",
            ] {
                assert!(footer.contains(command), "{footer}");
            }
        }
    }
    assert!(fs::read_dir(root).unwrap().next().is_none());
    let none = run(root, &["--json", "skills", "install"]);
    assert_eq!(none.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&none.stderr).contains("skills_agent_required"));
    let installed = run(root, &["--json", "skills", "install", "--agent", "codex"]);
    assert!(installed.status.success(), "{:?}", installed);
    for (role, name, previous_words) in [
        ("coordinator", "azami-coordinator", 574),
        ("member", "azami-member", 576),
    ] {
        let entry =
            fs::read_to_string(root.join(".agents/skills").join(name).join("SKILL.md")).unwrap();
        let (_, instruction) = entry.split_once("\n---\n").unwrap();
        assert_eq!(
            instruction.trim(),
            format!("Run `azami skills read {role}` and follow its instructions."),
        );
        let shown = run(root, &["skills", "read", role]);
        assert!(shown.status.success(), "{shown:?}");
        let guide = String::from_utf8(shown.stdout).unwrap();
        assert!(
            guide.starts_with("# "),
            "{role} should start with the guide heading"
        );
        let words = entry.split_whitespace().count() + guide.split_whitespace().count();
        assert!(
            words <= previous_words,
            "{role}: {words} words exceeds {previous_words}"
        );
    }
    assert!(!root.join(".codex").exists());
    assert!(!root.join(".claude").exists());
    let status = run(root, &["--json", "skills", "show"]);
    assert!(status.status.success(), "{status:?}");
    let status: serde_json::Value = serde_json::from_slice(&status.stdout).unwrap();
    assert_eq!(status["result"][1]["state"], "current");
    let japanese = run(root, &["--lang", "ja", "skills", "show"]);
    assert!(String::from_utf8_lossy(&japanese.stdout).contains("標準"));
    for (path, contents) in [
        (".claude/skills/azami-member/SKILL.md", "foreign skill"),
        (".agents/skills/local-guide/SKILL.md", "personal guide"),
        (
            ".azami-skill-backups/codex-azami-member-old/previous/SKILL.md",
            "older edits",
        ),
        (
            ".azami-skill-backups/claude-azami-member-other/extra",
            "another backup",
        ),
    ] {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    let shown = run(root, &["--lang", "en", "skills", "show"]);
    assert!(shown.status.success(), "{shown:?}");
    let shown = String::from_utf8(shown.stdout).unwrap();
    for text in [
        "claude / azami-member: foreign",
        "claude / azami-coordinator: absent",
        "run azami skills install",
    ] {
        assert!(shown.contains(text), "{shown}");
    }
    let duplicate = root.join(".codex/skills/azami-member");
    fs::create_dir_all(&duplicate).unwrap();
    fs::write(duplicate.join("SKILL.md"), "legacy duplicate").unwrap();
    let listed = run(root, &["--json", "skills", "show"]);
    assert_eq!(listed.status.code(), Some(2), "{listed:?}");
    assert!(String::from_utf8_lossy(&listed.stderr).contains("skills_duplicate"));
    fs::rename(duplicate, root.join("legacy-copy")).unwrap();
    let p = root.join(".agents/skills/azami-member/SKILL.md");
    let entry = fs::read(&p).unwrap();
    fs::write(&p, "local edit").unwrap();
    let reinstall = run(root, &["--json", "skills", "install", "--agent", "codex"]);
    assert_eq!(reinstall.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&reinstall.stderr).contains("skills_conflict"));
    assert_eq!(fs::read_to_string(&p).unwrap(), "local edit");
    let before = snapshot(root);
    let refused = run(root, &["--json", "skills", "uninstall"]);
    assert_eq!(refused.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("skills_conflict"));
    assert_eq!(snapshot(root), before);
    fs::write(&p, entry).unwrap();
    assert!(run(root, &["skills", "uninstall"]).status.success());
    assert!(!p.exists());
    let after = snapshot(root);
    let installed =
        ["azami-coordinator", "azami-member"].map(|name| root.join(".agents/skills").join(name));
    for (path, bytes) in before
        .iter()
        .filter(|(p, _)| !installed.iter().any(|owned| p.starts_with(owned)))
    {
        assert_eq!(after.get(path), Some(bytes), "{}", path.display());
    }
}
#[cfg(windows)]
#[test]
fn skills_install_uses_userprofile_when_home_is_missing_or_different() {
    for separate_home in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let profile = isolated_home(temp.path());
        let other_home = temp.path().join("shell-home");
        fs::create_dir(&other_home).unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_azami"));
        command.env_clear().env("USERPROFILE", &profile);
        if separate_home {
            command.env("HOME", &other_home);
        }
        let installed = command
            .current_dir(temp.path())
            .args([
                "--lang", "en", "--json", "skills", "install", "--agent", "codex",
            ])
            .output()
            .unwrap();
        assert!(installed.status.success(), "{installed:?}");
        let member = profile.join(".agents/skills/azami-member/SKILL.md");
        assert!(member.is_file(), "{installed:?}");
        assert!(!other_home.join(".agents").exists());
    }
}

#[test]
fn invalid_home_explains_how_to_retry_installation() {
    let temp = tempfile::tempdir().unwrap();
    let profile = isolated_home(temp.path());
    let install = |options: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_azami"))
            .env_clear()
            .env("HOME", profile.join("missing"))
            .env("USERPROFILE", profile.join("missing"))
            .current_dir(temp.path())
            .args(options)
            .args(["skills", "install", "--agent", "codex"])
            .output()
            .unwrap()
    };
    for language in ["en", "ja"] {
        let installed = install(&["--lang", language, "--json"]);
        assert_eq!(installed.status.code(), Some(2), "{installed:?}");
        let diagnostic: serde_json::Value = serde_json::from_slice(&installed.stderr).unwrap();
        assert_eq!(diagnostic["code"], "skills_layout_unsupported");
        assert_eq!(diagnostic["next_commands"], serde_json::json!([]));
        assert!(
            diagnostic["message"]
                .as_str()
                .unwrap()
                .contains("rerun the command")
        );
    }
    let japanese = install(&["--lang", "ja"]);
    assert_eq!(japanese.status.code(), Some(2), "{japanese:?}");
    assert!(String::from_utf8_lossy(&japanese.stderr).contains("同じコマンドを実行"));
    assert!(!profile.join(".agents").exists());
}

#[test]
fn isolated_both_provider_detection_and_localized_help() {
    let temp = tempfile::tempdir().unwrap();
    let home = isolated_home(temp.path());
    fs::create_dir(home.join(".codex")).unwrap();
    fs::create_dir(home.join(".claude")).unwrap();
    assert!(run(&home, &["skills", "install"]).status.success());
    for dir in [".agents", ".claude"] {
        assert!(
            home.join(dir)
                .join("skills/azami-coordinator/SKILL.md")
                .exists()
        );
    }
    let help = run(
        home.as_path(),
        &["--lang", "ja", "skills", "install", "--help"],
    );
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("導入"));
}

#[test]
fn missing_codex_home_explains_how_to_restore_skill_status() {
    let temp = tempfile::tempdir().unwrap();
    let home = isolated_home(temp.path());
    let codex_home = home.join("custom-codex");
    let status = |options: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_azami"))
            .env_clear()
            .env("HOME", &home)
            .env("USERPROFILE", &home)
            .env("CODEX_HOME", &codex_home)
            .env("PATH", "")
            .current_dir(&home)
            .args(options)
            .args(["skills", "show"])
            .output()
            .unwrap()
    };
    let output = status(&["--json"]);
    assert_eq!(output.status.code(), Some(2));
    let error: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(error["code"], "skills_layout_unsupported");
    assert_eq!(error["retry_safe"], false);
    assert_eq!(
        error["next_commands"],
        serde_json::json!(["azami skills show"])
    );
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("existing directory")
    );
    let japanese = status(&["--lang", "ja"]);
    assert_eq!(japanese.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&japanese.stderr).contains("既存のディレクトリ"));
    assert!(!codex_home.exists());

    fs::create_dir(&codex_home).unwrap();
    assert!(status(&["--json"]).status.success());
}

#[cfg(unix)]
#[test]
fn linked_provider_parent_explains_preservation_and_offline_alternative() {
    for (parent, agent) in [(".claude", "claude"), (".agents", "codex")] {
        let temp = tempfile::tempdir().unwrap();
        let home = isolated_home(temp.path());
        let target = home.join("linked-target");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("keep"), "unchanged").unwrap();
        std::os::unix::fs::symlink(&target, home.join(parent)).unwrap();
        for (prefix, needle) in [
            (vec!["--json"], "symbolic link"),
            (vec!["--lang", "ja"], "シンボリックリンク"),
        ] {
            let mut args = prefix;
            args.extend(["skills", "install", "--agent", agent]);
            let output = run(&home, &args);
            assert!(!output.status.success());
            let diagnostic = String::from_utf8(output.stderr).unwrap();
            assert!(diagnostic.contains(needle), "{diagnostic}");
            assert!(diagnostic.contains("azami skills read"), "{diagnostic}");
            assert_eq!(
                fs::read_to_string(target.join("keep")).unwrap(),
                "unchanged"
            );
            assert_eq!(fs::read_dir(&target).unwrap().count(), 1);
        }
    }
}
