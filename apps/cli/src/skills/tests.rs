use super::*;
use std::{fs, path::Path};
use storage::{Context, Notice};
fn fixture() -> (tempfile::TempDir, Context) {
    fixture_in(None)
}

fn fixture_in(scratch: Option<&Path>) -> (tempfile::TempDir, Context) {
    let temp = match scratch {
        Some(directory) => tempfile::tempdir_in(directory),
        None => tempfile::tempdir(),
    }
    .expect("create a private skills fixture directory");
    let home = temp.path().join("home");
    let cwd = temp.path().join("repo");
    fs::create_dir(&home).unwrap();
    fs::create_dir(&cwd).unwrap();
    fs::create_dir(cwd.join(".git")).unwrap();
    let c = Context {
        codex_home: home.join(".codex"),
        home,
        cwd,
        detected: vec![Agent::Codex, Agent::Claude],
        claude_config_override: false,
    };
    (temp, c)
}
fn install(c: &Context) -> Result<Vec<storage::Entry>, SkillsError> {
    c.run(SkillsCommand::Install { agent: None }, |_, _, _| {})
}
fn install_codex(c: &Context) -> Result<Vec<storage::Entry>, SkillsError> {
    c.run(
        SkillsCommand::Install {
            agent: Some(Agent::Codex),
        },
        |_, _, _| {},
    )
}
#[test]
fn codex_config_ignores_a_disable_rule_for_another_skill() {
    let (_temp, c) = fixture();
    let config = c.home.join(".codex/config.toml");
    fs::create_dir(config.parent().unwrap()).unwrap();
    let settings = "[[skills.config]]\npath = '~/.codex/skills/other/SKILL.md'\nenabled = false\n";
    fs::write(&config, settings).unwrap();

    let installed = install(&c).unwrap();
    assert_eq!(installed.len(), 4);
    assert!(installed.iter().all(|entry| !entry.disabled_by_codex));
    assert_eq!(fs::read_to_string(config).unwrap(), settings);
}

#[test]
fn codex_config_blocks_install_and_reports_config_separately_from_file_state() {
    let (_temp, c) = fixture();
    let config = c.home.join(".codex/config.toml");
    fs::create_dir(config.parent().unwrap()).unwrap();
    let settings =
        "[[skills.config]]\npath = '~/.agents/skills/azami-member/SKILL.md'\nenabled = false\n";
    fs::write(&config, settings).unwrap();

    assert!(matches!(
        install_codex(&c),
        Err(SkillsError::DisabledByCodex {
            skill: "azami-member",
            ..
        })
    ));
    assert!(!c.home.join(".agents").exists());
    assert!(!c.home.join(".claude").exists());
    let status = c.run(SkillsCommand::Show, |_, _, _| {}).unwrap();
    let disabled: Vec<_> = status
        .iter()
        .filter(|entry| entry.disabled_by_codex)
        .collect();
    assert_eq!(disabled.len(), 1);
    assert_eq!(disabled[0].skill, "azami-member");
    assert_eq!(disabled[0].state, "absent");
    c.run(
        SkillsCommand::Install {
            agent: Some(Agent::Claude),
        },
        |_, _, _| {},
    )
    .unwrap();
    assert!(!c.home.join(".agents").exists());
    assert_eq!(fs::read_to_string(config).unwrap(), settings);
}

#[test]
fn codex_config_uses_last_match_and_preserves_disabled_installed_skills() {
    let (_temp, c) = fixture();
    let config = c.home.join(".codex/config.toml");
    fs::create_dir(config.parent().unwrap()).unwrap();
    let path_rule =
        "[[skills.config]]\npath = '~/.agents/skills/azami-coordinator/SKILL.md'\nenabled = true\n";
    let name_rule = "[[skills.config]]\nname = 'azami-coordinator'\nenabled = false\n";
    fs::write(&config, format!("{name_rule}{path_rule}")).unwrap();
    install(&c).unwrap();
    let manifest = c
        .home
        .join(".agents/skills/azami-coordinator/.azami-owned.json");
    let installed = fs::read(&manifest).unwrap();

    let settings = format!("{path_rule}{name_rule}");
    fs::write(&config, &settings).unwrap();
    assert!(matches!(
        install_codex(&c),
        Err(SkillsError::DisabledByCodex {
            skill: "azami-coordinator",
            ..
        })
    ));
    let status = c.run(SkillsCommand::Show, |_, _, _| {}).unwrap();
    assert!(
        status
            .iter()
            .any(|entry| entry.state == "current" && entry.disabled_by_codex)
    );
    assert_eq!(fs::read(&manifest).unwrap(), installed);
    c.run(
        SkillsCommand::Uninstall {
            agent: Some(Agent::Codex),
        },
        |_, _, _| {},
    )
    .unwrap();
    assert!(!manifest.exists());
    assert_eq!(fs::read_to_string(config).unwrap(), settings);
}

#[test]
fn codex_config_ignores_other_skills_keys() {
    let (_temp, c) = fixture();
    let config = c.codex_home.join("config.toml");
    fs::create_dir(&c.codex_home).unwrap();
    let settings = "[skills]\ninclude_instructions = false\nmax_context_tokens = 256\nbundled = { enabled = false }\nfuture_key = true\n";
    fs::write(&config, settings).unwrap();
    c.run(SkillsCommand::Show, |_, _, _| panic!("unexpected warning"))
        .unwrap();
    assert_eq!(install(&c).unwrap().len(), 4);
    assert_eq!(fs::read_to_string(config).unwrap(), settings);
}

#[test]
fn codex_config_warns_and_ignores_malformed_rules() {
    for settings in [
        "skills = []\n",
        "[skills]\nconfig = 'not an array'\n",
        "[[skills.config]]\nname = 'azami-member'\nenabled = 'not a boolean'\n",
    ] {
        let (_temp, c) = fixture();
        let config = c.codex_home.join("config.toml");
        fs::create_dir(&c.codex_home).unwrap();
        fs::write(&config, settings).unwrap();
        for command in [SkillsCommand::Show, SkillsCommand::Install { agent: None }] {
            let mut warnings = 0;
            let entries = c
                .run(command, |agent, path, notice| {
                    if notice == Notice::IgnoredCodexConfig {
                        assert_eq!(agent, Agent::Codex);
                        assert_eq!(path, config);
                        warnings += 1;
                    }
                })
                .unwrap();
            assert_eq!(warnings, 1, "{settings}");
            assert!(entries.iter().all(|entry| !entry.disabled_by_codex));
        }
        assert_eq!(fs::read_to_string(config).unwrap(), settings);
    }
}

#[test]
fn codex_config_skips_rules_with_both_or_neither_selector() {
    let (_temp, c) = fixture();
    let config = c.codex_home.join("config.toml");
    fs::create_dir(&c.codex_home).unwrap();
    fs::write(
        &config,
        concat!(
            "[[skills.config]]\nname = 'azami-member'\nenabled = false\n",
            "[[skills.config]]\nname = 'azami-member'\n",
            "path = '~/.agents/skills/azami-member/SKILL.md'\nenabled = true\n",
            "[[skills.config]]\nenabled = true\n",
        ),
    )
    .unwrap();
    let mut warnings = 0;
    let entries = c
        .run(SkillsCommand::Show, |_, _, notice| {
            if notice == Notice::IgnoredCodexConfig {
                warnings += 1;
            }
        })
        .unwrap();
    assert_eq!(warnings, 1);
    assert_eq!(
        entries
            .iter()
            .filter(|entry| entry.disabled_by_codex)
            .count(),
        1
    );
    assert!(matches!(
        install_codex(&c),
        Err(SkillsError::DisabledByCodex {
            skill: "azami-member",
            ..
        })
    ));
}

#[test]
fn codex_config_resolves_relative_selectors_from_the_config_directory() {
    let (_temp, c) = fixture();
    fs::create_dir(&c.codex_home).unwrap();
    fs::write(
        c.codex_home.join("config.toml"),
        "[[skills.config]]\npath = '../.agents/skills/azami-coordinator/SKILL.md'\nenabled = false\n",
    ).unwrap();
    assert!(matches!(
        install_codex(&c),
        Err(SkillsError::DisabledByCodex {
            skill: "azami-coordinator",
            ..
        })
    ));
}

#[test]
fn custom_codex_home_controls_rules_and_legacy_duplicates_only() {
    let (temp, mut c) = fixture();
    fs::create_dir(&c.codex_home).unwrap();
    fs::write(
        c.codex_home.join("config.toml"),
        "[[skills.config]]\nname = 'azami-coordinator'\nenabled = false\n",
    )
    .unwrap();
    c.codex_home = temp.path().join("custom-codex");
    fs::create_dir(&c.codex_home).unwrap();
    let config = c.codex_home.join("config.toml");
    let settings = "[[skills.config]]\npath = '../home/.agents/skills/azami-member/SKILL.md'\nenabled = true\n";
    fs::write(&config, settings).unwrap();
    assert_eq!(install(&c).unwrap().len(), 4);
    assert!(
        c.home
            .join(".agents/skills/azami-coordinator/SKILL.md")
            .is_file()
    );
    assert_eq!(fs::read_to_string(&config).unwrap(), settings);

    fs::write(&config, settings.replace("true", "false")).unwrap();
    assert!(matches!(
        install_codex(&c),
        Err(SkillsError::DisabledByCodex { skill: "azami-member", config: found }) if found == config
    ));
    let legacy = c.codex_home.join("skills/azami-member");
    fs::create_dir_all(&legacy).unwrap();
    assert_eq!(install(&c).unwrap().len(), 3);
    fs::write(&config, settings).unwrap();
    assert!(matches!(
        install(&c),
        Err(SkillsError::Duplicate(found)) if found == legacy
    ));
}

#[test]
fn automatic_install_skips_one_disabled_codex_role_with_winning_rule_location() {
    let (_temp, c) = fixture();
    fs::create_dir(&c.codex_home).unwrap();
    let config = c.codex_home.join("config.toml");
    let settings = concat!(
        "[skills]\n",
        "config = [\n",
        "  { name = 'azami-member', enabled = false },\n",
        "  { name = 'azami-member', enabled = true },\n",
        "  { path = '../.agents/skills/azami-member/SKILL.md', enabled = false },\n",
        "]\n",
    );
    fs::write(&config, settings).unwrap();
    let disabled = c.home.join(".agents/skills/azami-member/SKILL.md");
    fs::create_dir_all(disabled.parent().unwrap()).unwrap();
    fs::write(&disabled, "local skill content").unwrap();

    let mut warnings = Vec::new();
    let entries = c
        .run(
            SkillsCommand::Install { agent: None },
            |agent, path, notice| {
                if let Notice::SkippedCodexSkill { skill, line } = notice {
                    warnings.push((agent, path.to_owned(), skill, line));
                }
            },
        )
        .unwrap();
    assert_eq!(
        warnings,
        [(Agent::Codex, config.clone(), "azami-member", 5)]
    );
    assert_eq!(entries.len(), 3);
    assert!(entries.iter().all(|entry| entry.state == "current"));
    assert!(
        c.home
            .join(".agents/skills/azami-coordinator/SKILL.md")
            .is_file()
    );
    assert!(
        c.home
            .join(".claude/skills/azami-member/SKILL.md")
            .is_file()
    );
    assert_eq!(fs::read_to_string(disabled).unwrap(), "local skill content");
    assert_eq!(fs::read_to_string(config).unwrap(), settings);
}

#[test]
fn automatic_install_with_all_codex_roles_disabled_only_installs_other_providers() {
    for claude_detected in [false, true] {
        let (_temp, mut c) = fixture();
        if !claude_detected {
            c.detected = vec![Agent::Codex];
        }
        fs::create_dir(&c.codex_home).unwrap();
        fs::write(
            c.codex_home.join("config.toml"),
            concat!(
                "[[skills.config]]\nname = 'azami-coordinator'\nenabled = false\n",
                "[[skills.config]]\nname = 'azami-member'\nenabled = false\n",
            ),
        )
        .unwrap();
        let mut warnings = Vec::new();
        let entries = c
            .run(SkillsCommand::Install { agent: None }, |_, _, notice| {
                if let Notice::SkippedCodexSkill { skill, line } = notice {
                    warnings.push((skill, line));
                }
            })
            .unwrap();
        assert_eq!(warnings, [("azami-coordinator", 3), ("azami-member", 6)]);
        assert_eq!(entries.len(), if claude_detected { 2 } else { 0 });
        assert!(
            entries
                .iter()
                .all(|entry| entry.agent == Agent::Claude && entry.state == "current")
        );
        assert!(!c.home.join(".agents").exists());
    }
}

#[test]
fn automatic_install_with_no_disabled_roles_installs_both_providers_without_warning() {
    let (_temp, c) = fixture();
    fs::create_dir(&c.codex_home).unwrap();
    fs::write(
        c.codex_home.join("config.toml"),
        concat!(
            "[[skills.config]]\nname = 'azami-member'\nenabled = false\n",
            "[[skills.config]]\nname = 'azami-member'\nenabled = true\n",
        ),
    )
    .unwrap();
    let entries = c
        .run(SkillsCommand::Install { agent: None }, |_, _, notice| {
            assert!(!matches!(notice, Notice::SkippedCodexSkill { .. }));
        })
        .unwrap();
    assert_eq!(entries.len(), 4);
    assert!(entries.iter().all(|entry| entry.state == "current"));
}

#[test]
fn canonical_metadata_and_budgets() {
    for (b, guide) in BUNDLES.iter().zip(ROLE_GUIDES) {
        let front = b
            .markdown
            .strip_prefix("---\n")
            .unwrap()
            .split_once("\n---\n")
            .unwrap();
        let value: serde_json::Value = serde_saphyr::from_str(front.0).unwrap();
        assert_eq!(value["name"].as_str(), Some(b.name));
        assert!(value["description"].as_str().is_some());
        assert_eq!(value["disable-model-invocation"].as_bool(), Some(true));
        let policy: serde_json::Value = serde_saphyr::from_str(b.policy).unwrap();
        assert_eq!(
            policy["policy"]["allow_implicit_invocation"].as_bool(),
            Some(false)
        );
        let words = front.1.split_whitespace().count() + guide.split_whitespace().count();
        assert!((350..=550).contains(&words), "{} {words}", b.name);
        assert!(b.markdown.lines().count() + guide.lines().count() <= 90);
    }
    assert!(
        serde_saphyr::from_str::<serde_json::Value>(
            "name: demo\ndescription: scope: work\ndisable-model-invocation: true"
        )
        .is_err()
    );
}
#[test]
fn install_repeat_status_uninstall_preserves_other_skills() {
    let (_t, c) = fixture();
    let entries = install(&c).unwrap();
    assert_eq!(entries.len(), 4);
    assert!(entries.iter().all(|e| e.state == "current"));
    assert!(entries.iter().all(|e| e.retained_paths.is_empty()));
    let p = c.home.join(".agents/skills/azami-member/SKILL.md");
    assert_eq!(fs::read_to_string(&p).unwrap(), BUNDLES[1].markdown);
    let before = fs::metadata(&p).unwrap().modified().unwrap();
    let backups = c.home.join(".azami-skill-backups");
    for _ in 0..3 {
        let mut notices = Vec::new();
        let entries = c
            .run(
                SkillsCommand::Install { agent: None },
                |_, path, retained| {
                    if retained == Notice::Retained {
                        notices.push(path.to_owned());
                    }
                },
            )
            .unwrap();
        assert!(notices.is_empty());
        assert!(entries.iter().all(|entry| entry.retained_paths.is_empty()));
        assert!(fs::read_dir(&backups).unwrap().next().is_none());
    }
    assert_eq!(fs::metadata(&p).unwrap().modified().unwrap(), before);
    fs::create_dir(c.home.join(".agents/skills/foreign")).unwrap();
    c.run(SkillsCommand::Uninstall { agent: None }, |_, _, _| {})
        .unwrap();
    assert!(!p.exists());
    assert!(c.home.join(".agents/skills/foreign").exists());
}

#[test]
fn update_drops_the_previous_stock_revision_after_publication() {
    let (_temp, c) = fixture();
    install(&c).unwrap();
    let replacement = Bundle {
        plugin: None,
        name: BUNDLES[0].name,
        markdown: "A new bundled revision",
        policy: BUNDLES[0].policy,
    };
    c.change(Agent::Codex, &replacement, true, &mut |_, _, notice| {
        assert!(notice != Notice::Retained);
    })
    .unwrap();
    let installed = c.home.join(".agents/skills/azami-coordinator/SKILL.md");
    assert_eq!(fs::read_to_string(installed).unwrap(), replacement.markdown);
    assert_eq!(
        fs::read_dir(c.home.join(".azami-skill-backups"))
            .unwrap()
            .count(),
        0
    );
}

#[test]
fn install_cleans_only_completed_backups_with_stock_contents() {
    let (_temp, c) = fixture();
    install(&c).unwrap();
    c.run(SkillsCommand::Uninstall { agent: None }, |_, _, _| {})
        .unwrap();
    let root = c.home.join(".azami-skill-backups");
    let backup = |prefix: &str| {
        fs::read_dir(&root)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| {
                path.file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .starts_with(prefix)
            })
            .unwrap()
    };
    let stock = backup("codex-azami-coordinator-");
    let edited = backup("claude-azami-coordinator-");
    let interrupted = backup("codex-azami-member-");
    let unknown = backup("claude-azami-member-");

    fs::write(edited.join("previous/SKILL.md"), "Edited by hand").unwrap();
    let manifest_file = edited.join("previous/.azami-owned.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest_file).unwrap()).unwrap();
    manifest["files"]["SKILL.md"] = hash(b"Edited by hand").into();
    fs::write(&manifest_file, serde_json::to_vec(&manifest).unwrap()).unwrap();

    let manifest_file = unknown.join("previous/.azami-owned.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest_file).unwrap()).unwrap();
    manifest["revision"] = "unrecognized-revision".into();
    fs::write(&manifest_file, serde_json::to_vec(&manifest).unwrap()).unwrap();

    fs::create_dir(interrupted.join("new")).unwrap();
    fs::write(interrupted.join("new/SKILL.md"), "Publication interrupted").unwrap();
    for _ in 0..2 {
        let entries = install(&c).unwrap();
        assert!(!stock.exists());
        assert_eq!(
            fs::read_to_string(edited.join("previous/SKILL.md")).unwrap(),
            "Edited by hand"
        );
        assert_eq!(
            fs::read_to_string(interrupted.join("previous/SKILL.md")).unwrap(),
            BUNDLES[1].markdown
        );
        assert_eq!(
            fs::read_to_string(interrupted.join("new/SKILL.md")).unwrap(),
            "Publication interrupted"
        );
        assert_eq!(
            fs::read_to_string(unknown.join("previous/SKILL.md")).unwrap(),
            BUNDLES[1].markdown
        );
        assert_eq!(
            entries
                .iter()
                .flat_map(|entry| &entry.retained_paths)
                .count(),
            3
        );
    }
}

#[test]
fn backup_changed_after_first_verification_is_restored() {
    for atomic_replace in [false, true] {
        let (_temp, c) = fixture();
        install_codex(&c).unwrap();
        c.run(
            SkillsCommand::Uninstall {
                agent: Some(Agent::Codex),
            },
            |_, _, _| {},
        )
        .unwrap();
        let root = c.home.join(".azami-skill-backups");
        let original = fs::read_dir(&root)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| {
                path.file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .starts_with("codex-azami-member-")
            })
            .unwrap();
        let expected = original.clone();
        storage::CHECKPOINT.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move |phase, path| {
                if phase == "stock-backup-verified" && path == expected {
                    let skill = path.join("previous/SKILL.md");
                    if atomic_replace {
                        let replacement = skill.with_file_name("replacement.md");
                        fs::write(&replacement, "edited after verification").unwrap();
                        fs::rename(replacement, skill).unwrap();
                    } else {
                        fs::write(skill, "edited after verification").unwrap();
                    }
                }
                Ok(())
            }));
        });
        let result = install_codex(&c);
        storage::CHECKPOINT.with(|hook| *hook.borrow_mut() = None);
        let entries = result.unwrap();
        assert_eq!(
            fs::read_to_string(original.join("previous/SKILL.md")).unwrap(),
            "edited after verification"
        );
        let retained = entries
            .iter()
            .flat_map(|entry| &entry.retained_paths)
            .collect::<Vec<_>>();
        assert_eq!(retained, [&original]);
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
    }
}

#[test]
fn older_empty_skill_backups_are_ignored_without_deleting_them() {
    let (_temp, c) = fixture();
    let backups = c.home.join(".azami-skill-backups");
    let empty = backups.join("codex-azami-member-unix-ms-1-empty");
    let retained = backups.join("codex-azami-member-unix-ms-2-retained");
    fs::create_dir_all(&empty).unwrap();
    fs::create_dir_all(&retained).unwrap();
    fs::write(retained.join("SKILL.md"), "retained content").unwrap();

    let mut notices = Vec::new();
    c.run(SkillsCommand::Install { agent: None }, |_, path, saved| {
        if saved == Notice::Retained {
            notices.push(path.to_owned());
        }
    })
    .unwrap();
    assert_eq!(notices.as_slice(), std::slice::from_ref(&retained));
    let entries = c.run(SkillsCommand::Show, |_, _, _| {}).unwrap();
    let member = entries
        .iter()
        .find(|entry| entry.agent == Agent::Codex && entry.skill == "azami-member")
        .unwrap();
    assert_eq!(member.retained_paths, [retained]);
    assert!(fs::read_dir(empty).unwrap().next().is_none());
}
#[test]
fn foreign_or_modified_targets_block_all_mutation() {
    let (_t, c) = fixture();
    let p = c.home.join(".claude/skills/azami-member");
    fs::create_dir_all(&p).unwrap();
    fs::write(p.join("SKILL.md"), "foreign").unwrap();
    assert!(install(&c).is_err());
    assert!(!c.home.join(".agents").exists());
    fs::remove_dir_all(&p).unwrap();
    install(&c).unwrap();
    fs::write(p.join("extra"), "keep").unwrap();
    assert!(install(&c).is_err());
    assert!(
        c.run(SkillsCommand::Uninstall { agent: None }, |_, _, _| {})
            .is_err()
    );
    assert!(p.join("extra").exists());
    let e = c.run(SkillsCommand::Show, |_, _, _| {}).unwrap();
    assert!(e.iter().any(|e| e.state == "modified"));
}
#[test]
fn none_detected_explicit_selection_and_overrides() {
    let (_t, mut c) = fixture();
    c.detected.clear();
    assert!(matches!(install(&c), Err(SkillsError::NoAgent)));
    c.run(
        SkillsCommand::Install {
            agent: Some(Agent::Codex),
        },
        |_, _, _| {},
    )
    .unwrap();
    assert!(!c.home.join(".claude").exists());
    c.claude_config_override = true;
    assert!(install(&c).is_err());
}
#[test]
fn repository_and_legacy_duplicates_are_rejected() {
    for root in ["legacy", "repository"] {
        let (_t, c) = fixture();
        let p = if root == "legacy" {
            c.home.join(".codex/skills/azami-member")
        } else {
            c.cwd.join(".agents/skills/azami-member")
        };
        fs::create_dir_all(&p).unwrap();
        assert!(install(&c).is_err());
        assert!(!c.home.join(".claude").exists());
    }
}
#[cfg(unix)]
#[test]
fn links_and_hardlinks_are_never_modified() {
    use std::os::unix::fs::symlink;
    let (_t, c) = fixture();
    fs::create_dir(c.home.join(".agents")).unwrap();
    symlink(c.home.join(".agents"), c.home.join(".claude")).unwrap();
    assert!(install(&c).is_err());
    assert!(!c.home.join(".agents/skills").exists());
    fs::remove_file(c.home.join(".claude")).unwrap();
    install(&c).unwrap();
    let p = c.home.join(".agents/skills/azami-member/SKILL.md");
    fs::hard_link(&p, c.home.join("saved")).unwrap();
    assert!(install(&c).is_err());
    assert!(c.home.join("saved").exists());
}
#[test]
fn same_version_content_revision_updates() {
    let (_t, c) = fixture();
    install(&c).unwrap();
    let dest = c.home.join(".agents/skills/azami-member");
    let p = dest.join(".azami-owned.json");
    let mut manifest: serde_json::Value = serde_json::from_slice(&fs::read(&p).unwrap()).unwrap();
    fs::write(dest.join("SKILL.md"), "old revision").unwrap();
    manifest["files"]["SKILL.md"] = hash(b"old revision").into();
    manifest["revision"] = "previous".into();
    fs::write(&p, serde_json::to_vec(&manifest).unwrap()).unwrap();
    assert!(
        c.run(SkillsCommand::Show, |_, _, _| {})
            .unwrap()
            .iter()
            .any(|e| e.state == "outdated")
    );
    install(&c).unwrap();
    assert_eq!(
        fs::read_to_string(dest.join("SKILL.md")).unwrap(),
        BUNDLES[1].markdown
    );
}

#[test]
fn held_lock_prevents_another_mutation_and_status_is_read_only() {
    let (_t, c) = fixture();
    install(&c).unwrap();
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(c.home.join(".agents/skills/.azami-skills.lock"))
        .unwrap();
    lock.lock().unwrap();
    assert!(matches!(install(&c), Err(SkillsError::Busy(_))));
    assert!(c.run(SkillsCommand::Show, |_, _, _| {}).is_ok());
}
#[cfg(unix)]
#[test]
fn changed_layout_after_preview_is_rejected() {
    use std::os::unix::fs::symlink;
    let (_t, c) = fixture();
    install(&c).unwrap();
    let outside = c.home.join("outside");
    fs::create_dir(&outside).unwrap();
    let mut changed = false;
    let result = c.run(
        SkillsCommand::Install {
            agent: Some(Agent::Codex),
        },
        |_, _, _| {
            if !changed {
                let root = c.home.join(".agents/skills");
                fs::rename(&root, c.home.join("saved-root")).unwrap();
                symlink(&outside, &root).unwrap();
                changed = true;
            }
        },
    );
    assert!(result.is_err());
    assert!(fs::read_dir(&outside).unwrap().next().is_none());
}

fn make_outdated(c: &Context) {
    let path = c
        .home
        .join(".agents/skills/azami-coordinator/.azami-owned.json");
    let mut m: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    m["revision"] = "old".into();
    fs::write(path, serde_json::to_vec(&m).unwrap()).unwrap();
}

#[test]
fn interrupted_staging_is_preserved_and_install_starts_fresh() {
    let scratch = std::env::var_os("AZAMI_TEST_SKILLS_SCRATCH");
    for operation in ["install", "update", "uninstall"] {
        for boundary in [
            "work-created",
            "new-created",
            "SKILL.md",
            "agents/openai.yaml",
            "manifest-written",
            "before-retain",
            "retained",
            "published",
        ] {
            if operation == "install" && ["before-retain", "retained"].contains(&boundary)
                || operation == "uninstall"
                    && !["work-created", "before-retain", "retained"].contains(&boundary)
            {
                continue;
            }
            let (_temp, c) = fixture_in(scratch.as_deref().map(Path::new));
            if operation != "install" {
                install(&c).unwrap();
                make_outdated(&c);
            }
            storage::CHECKPOINT.with(|h| {
                *h.borrow_mut() = Some(Box::new(move |name, path| {
                    if name == boundary {
                        Err(SkillsError::Recovery(path.into()))
                    } else {
                        Ok(())
                    }
                }))
            });
            let command = if operation == "uninstall" {
                SkillsCommand::Uninstall {
                    agent: Some(Agent::Codex),
                }
            } else {
                SkillsCommand::Install {
                    agent: Some(Agent::Codex),
                }
            };
            let result = c.run(command, |_, _, _| {});
            storage::CHECKPOINT.with(|h| *h.borrow_mut() = None);
            assert!(result.is_err(), "{operation}/{boundary}");
            let root = c.home.join(".azami-skill-backups");
            let before = snapshot(&root);
            let empty_work = boundary == "work-created"
                || (operation == "uninstall" && boundary == "before-retain")
                || (operation == "install" && boundary == "published");
            assert_eq!(before.is_empty(), empty_work, "{operation}/{boundary}");
            install(&c).unwrap();
            let after = snapshot(&root);
            for (path, content) in before {
                assert_eq!(
                    after.get(&path),
                    Some(&content),
                    "{operation}/{boundary}: {path:?}"
                );
            }
            assert!(
                c.run(SkillsCommand::Show, |_, _, _| {})
                    .unwrap()
                    .iter()
                    .all(|e| e.state == "current")
            );
        }
    }
}
fn snapshot(root: &std::path::Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
    let mut out = std::collections::BTreeMap::new();
    for e in fs::read_dir(root).unwrap() {
        let path = e.unwrap().path();
        if path.is_dir() {
            out.insert(path.clone(), vec![]);
            out.extend(snapshot(&path));
        } else {
            out.insert(path.clone(), fs::read(path).unwrap());
        }
    }
    out
}
#[test]
fn edits_after_last_check_are_retained_without_deletion() {
    for boundary in ["before-retain", "retained"] {
        let (_temp, c) = fixture();
        install(&c).unwrap();
        let dest = c.home.join(".agents/skills/azami-coordinator");
        storage::CHECKPOINT.with(|h| {
            *h.borrow_mut() = Some(Box::new(move |name, work| {
                if name == boundary
                    && work
                        .file_name()
                        .unwrap()
                        .to_string_lossy()
                        .contains("azami-coordinator")
                {
                    let path = if name == "retained" {
                        work.join("previous")
                    } else {
                        dest.clone()
                    };
                    fs::write(path.join("SKILL.md"), "late edit").unwrap();
                }
                Ok(())
            }))
        });
        let result = c.run(
            SkillsCommand::Uninstall {
                agent: Some(Agent::Codex),
            },
            |_, _, _| {},
        );
        storage::CHECKPOINT.with(|h| *h.borrow_mut() = None);
        let entries = result.unwrap();
        assert!(entries[0].retained_paths.iter().any(|p| {
            fs::read_to_string(p.join("previous/SKILL.md"))
                .ok()
                .as_deref()
                == Some("late edit")
        }));
    }
}
#[cfg(unix)]
#[test]
fn replaced_parent_before_retention_is_rejected() {
    let (_temp, c) = fixture();
    install(&c).unwrap();
    let root = c.home.join(".agents/skills");
    let saved = c.home.join("saved");
    let original = root.clone();
    storage::CHECKPOINT.with(|h| {
        *h.borrow_mut() = Some(Box::new(move |name, _| {
            if name == "before-retain" {
                fs::rename(&root, &saved).unwrap();
                fs::create_dir(&root).unwrap();
            }
            Ok(())
        }))
    });
    let result = c.run(
        SkillsCommand::Uninstall {
            agent: Some(Agent::Codex),
        },
        |_, _, _| {},
    );
    storage::CHECKPOINT.with(|h| *h.borrow_mut() = None);
    assert!(result.is_err());
    assert!(c.home.join("saved/azami-coordinator/SKILL.md").exists());
    assert!(fs::read_dir(original).unwrap().next().is_none());
}

fn bundled_commands() -> Vec<Vec<String>> {
    let mut commands = Vec::new();
    for text in BUNDLES
        .iter()
        .map(|bundle| bundle.markdown)
        .chain(ROLE_GUIDES)
    {
        for line in text.lines() {
            let examples: Vec<&str> = if line.starts_with("azami ") {
                vec![line.split(" <<").next().unwrap()]
            } else {
                line.split('`')
                    .enumerate()
                    .filter_map(|(i, text)| {
                        (i % 2 == 1 && text.starts_with("azami ")).then_some(text)
                    })
                    .collect()
            };
            for example in examples {
                // The shell handles this redirection before invoking Azami.
                let example = example.trim_suffix(" </dev/null");
                // The bundled examples use single quotes, with no shell expansion.
                let mut args = Vec::new();
                let mut word = String::new();
                let mut quoted = false;
                for c in example.chars() {
                    if c == '\'' {
                        quoted.toggle();
                    } else if c.is_whitespace() && !quoted {
                        if !word.is_empty() {
                            args.push(std::mem::take(&mut word));
                        }
                    } else {
                        word.push(c);
                    }
                }
                assert!(!quoted, "unbalanced example: {example}");
                if !word.is_empty() {
                    args.push(word);
                }
                commands.push(args);
            }
        }
    }
    commands
}
#[test]
fn all_bundled_commands_parse_after_task_cutover() {
    use clap::{Parser, error::ErrorKind};

    for args in bundled_commands() {
        let parsed = crate::Cli::try_parse_from(&args);
        let unix_agents = cfg!(any(target_os = "macos", target_os = "linux"));
        let expected_error = match args
            .iter()
            .skip(1)
            .map(String::as_str)
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["member", "move", _, "--fresh", ..] if !unix_agents => {
                Some(ErrorKind::UnknownArgument)
            }
            ["agent", "create", ..] if !unix_agents && !cfg!(windows) => {
                Some(ErrorKind::InvalidSubcommand)
            }
            ["agent", "create", "claude", ..] if cfg!(windows) => Some(ErrorKind::InvalidValue),
            _ => None,
        };
        if let Some(expected) = expected_error {
            assert_eq!(
                parsed.err().map(|error| error.kind()),
                Some(expected),
                "{args:?}"
            );
            continue;
        }
        assert!(
            parsed.is_ok() || parsed.is_err_and(|error| error.kind() == ErrorKind::DisplayHelp),
            "bundled command rejected: {args:?}"
        );
    }
}
#[test]
fn cross_device_error_explains_supported_alternative() {
    let error = io_error(
        std::path::Path::new("/disposable/skills"),
        io::ErrorKind::CrossesDevices.into(),
    );
    assert_eq!(
        error.classification(),
        ("skills_layout_unsupported", false, "azami skills read", 2)
    );
    assert!(
        error
            .message(Language::English)
            .contains("different filesystem")
    );
}

const DECLARED_NAME: &str = "azami-fixture-supplement";
const DECLARED_MARKDOWN: &str = "# Fixture supplement\n";
const DECLARED_POLICY: &str = "policy:\n  allow_implicit_invocation: false\n";

fn declared(plugin: &'static str) -> Bundle {
    Bundle::declared(plugin, DECLARED_NAME, DECLARED_MARKDOWN, DECLARED_POLICY).unwrap()
}

fn apply_declared(
    context: &Context,
    command: SkillsCommand,
    bundle: &Bundle,
) -> Result<Vec<storage::Entry>, SkillsError> {
    context.run_bundles(command, std::slice::from_ref(bundle), |_, _, _| {})
}

#[test]
fn declared_bundle_installs_and_uninstalls_without_joining_the_core_inventory() {
    let (_temp, context) = fixture();
    let bundle = declared("fixture");
    let install = SkillsCommand::Install { agent: None };
    let installed = apply_declared(&context, install, &bundle).unwrap();
    assert_eq!(installed.len(), 2);
    for entry in installed {
        assert_eq!(entry.skill, DECLARED_NAME);
        assert_eq!(entry.state, "current");
        assert_eq!(
            fs::read_to_string(entry.path.join("SKILL.md")).unwrap(),
            DECLARED_MARKDOWN,
        );
        assert_eq!(
            fs::read_to_string(entry.path.join("agents/openai.yaml")).unwrap(),
            DECLARED_POLICY,
        );
        let record: serde_json::Value =
            serde_json::from_slice(&fs::read(entry.path.join(".azami-owned.json")).unwrap())
                .unwrap();
        assert_eq!(record["plugin"], "fixture");
    }
    let core = context.run(SkillsCommand::Show, |_, _, _| {}).unwrap();
    assert_eq!(core.len(), 4);
    assert!(core.iter().all(|entry| entry.skill != DECLARED_NAME));
    let mut help = Vec::new();
    execute_to(
        SkillsCommand::Read { role: None },
        true,
        Language::English,
        &mut help,
        false,
    )
    .unwrap();
    assert!(
        !String::from_utf8(help)
            .unwrap()
            .contains(DECLARED_MARKDOWN.trim())
    );
    assert!(
        !include_str!("../../assets/skill-revisions.txt")
            .lines()
            .any(|line| line.starts_with(DECLARED_NAME))
    );
    context
        .run(SkillsCommand::Uninstall { agent: None }, |_, _, _| {})
        .unwrap();
    let removed =
        apply_declared(&context, SkillsCommand::Uninstall { agent: None }, &bundle).unwrap();
    assert_eq!(removed.len(), 2);
    for entry in removed {
        assert_eq!(entry.state, "absent");
        assert!(!entry.path.exists());
        assert_eq!(entry.retained_paths.len(), 1);
        assert_eq!(
            fs::read_to_string(entry.retained_paths[0].join("previous/SKILL.md")).unwrap(),
            DECLARED_MARKDOWN,
        );
    }
}

#[test]
fn declared_bundle_preserves_local_edits_and_respects_codex_preferences() {
    let (_temp, context) = fixture();
    let bundle = declared("fixture");
    let config = context.codex_home.join("config.toml");
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    fs::write(
        &config,
        format!("[[skills.config]]\nname = '{DECLARED_NAME}'\nenabled = false\n"),
    )
    .unwrap();
    let installed =
        apply_declared(&context, SkillsCommand::Install { agent: None }, &bundle).unwrap();
    assert_eq!(installed.len(), 1);
    let entry = &installed[0];
    assert_eq!(entry.agent, Agent::Claude);
    let edited = entry.path.join("SKILL.md");
    fs::write(&edited, "Local additions").unwrap();
    for command in [
        SkillsCommand::Install { agent: None },
        SkillsCommand::Uninstall { agent: None },
    ] {
        assert!(matches!(
            apply_declared(&context, command, &bundle),
            Err(SkillsError::Conflict(_))
        ));
        assert_eq!(fs::read_to_string(&edited).unwrap(), "Local additions");
    }
}

#[test]
fn declared_bundle_rejects_collisions_and_retries_after_the_conflict_is_resolved() {
    assert!(matches!(
        Bundle::declared(
            "fixture",
            BUNDLES[0].name,
            DECLARED_MARKDOWN,
            DECLARED_POLICY
        ),
        Err(SkillsError::Duplicate(_))
    ));
    assert!(matches!(
        Bundle::declared("fixture", "../other", DECLARED_MARKDOWN, DECLARED_POLICY),
        Err(SkillsError::Layout(_))
    ));
    let (_temp, context) = fixture();
    let first = declared("fixture");
    let second = declared("other");
    let install = || SkillsCommand::Install {
        agent: Some(Agent::Codex),
    };
    let uninstall = || SkillsCommand::Uninstall { agent: None };
    let initial = apply_declared(&context, install(), &first).unwrap();
    assert!(matches!(
        apply_declared(&context, install(), &second),
        Err(SkillsError::Conflict(_))
    ));
    assert!(
        apply_declared(&context, uninstall(), &second)
            .unwrap()
            .is_empty()
    );
    let path = &initial[0].path;
    assert!(path.join("SKILL.md").exists());
    apply_declared(&context, uninstall(), &first).unwrap();

    let first_install = apply_declared(&context, install(), &second).unwrap();
    assert!(first_install[0].retained_paths.is_empty());
    let retry = apply_declared(&context, install(), &second).unwrap();
    assert_eq!(
        retry[0].installed_revision,
        first_install[0].installed_revision
    );
    assert_eq!(retry[0].retained_paths, first_install[0].retained_paths);
    apply_declared(&context, uninstall(), &second).unwrap();
    assert!(!path.exists());
}

#[test]
fn declared_install_api_reports_a_skipped_codex_only_destination() {
    const CHILD: &str = "AZAMI_TEST_DECLARED_INSTALL_CODEX_ONLY";
    if std::env::var_os(CHILD).is_some() {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        let mut notices = Vec::new();
        let installed = declared("fixture")
            .install(None, |agent, path, notice| {
                notices.push((agent, path.to_owned(), notice));
            })
            .unwrap();
        assert!(installed.is_empty());
        assert_eq!(
            notices,
            vec![(
                Agent::Codex,
                home.join(".codex/config.toml"),
                Notice::SkippedCodexSkill {
                    skill: DECLARED_NAME,
                    line: 3,
                },
            )],
        );
        assert!(!home.join(".agents/skills").exists());
        assert!(!home.join(".claude/skills").exists());
        return;
    }

    let (_temp, context) = fixture();
    fs::create_dir(&context.codex_home).unwrap();
    fs::write(
        context.codex_home.join("config.toml"),
        format!("[[skills.config]]\nname = '{DECLARED_NAME}'\nenabled = false\n"),
    )
    .unwrap();
    let home = context.home.canonicalize().unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "skills::tests::declared_install_api_reports_a_skipped_codex_only_destination",
            "--nocapture",
        ])
        .current_dir(&context.cwd)
        .env(CHILD, "1")
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env_remove("PATH")
        .env_remove("CODEX_HOME")
        .env_remove("CLAUDE_CONFIG_DIR")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr),
    );
}

#[test]
fn declared_cleanup_reports_an_edit_and_removes_the_unchanged_copy() {
    let (_temp, context) = fixture();
    let bundle = declared("fixture");
    let entries =
        apply_declared(&context, SkillsCommand::Install { agent: None }, &bundle).unwrap();
    let edited = entries
        .iter()
        .find(|entry| entry.agent == Agent::Claude)
        .unwrap()
        .path
        .join("SKILL.md");
    let unchanged = &entries
        .iter()
        .find(|entry| entry.agent == Agent::Codex)
        .unwrap()
        .path;
    fs::write(&edited, "Local edit").unwrap();
    let outcomes = context.uninstall_contribution(&bundle, |_, _, _| {});
    assert_eq!(outcomes.len(), 2);
    assert!(matches!(&outcomes[0], (Agent::Codex, Ok(()))));
    assert!(matches!(
        &outcomes[1],
        (Agent::Claude, Err(SkillsError::Conflict(_)))
    ));
    assert_eq!(fs::read_to_string(edited).unwrap(), "Local edit");
    assert!(!unchanged.exists());
}
