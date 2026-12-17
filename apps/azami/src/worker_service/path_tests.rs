use super::*;
use std::cell::{Cell, RefCell};

#[test]
fn path_keeps_absolute_entries_in_order_without_cwd_fallback() {
    assert_eq!(
        service_path(Some(std::ffi::OsStr::new(
            ":relative:/opt/node bin:.:/usr/bin::/opt/node bin"
        )))
        .unwrap(),
        "/opt/node bin:/usr/bin:/opt/node bin"
    );
    assert_eq!(service_path(None).unwrap(), "");
    assert_eq!(
        service_path(Some(std::ffi::OsStr::new("relative::."))).unwrap(),
        ""
    );
}

fn fixture() -> (tempfile::TempDir, Paths, Plan) {
    let temp = tempfile::tempdir().unwrap();
    let home = fs::canonicalize(temp.path()).unwrap();
    let paths = Paths::linux(home.clone(), nix::unistd::Uid::effective().as_raw());
    let plan = Plan {
        executable: "/bin/sh".into(),
        config: None,
        working_directory: home.clone(),
        provider_socket: home.join("herdr.sock"),
        provider_source: "default".into(),
        environment: BTreeMap::from([
            ("HOME".into(), string(&home).unwrap()),
            ("PATH".into(), MINIMAL_PATH.into()),
        ]),
    };
    (temp, paths, plan)
}

#[tokio::test]
async fn native_codex_in_local_bin_uses_service_path_and_dependency_environment() {
    let (_temp, paths, mut plan) = fixture();
    let bin = paths.home.join(".local/bin");
    let runtime = paths.home.join("node bin");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir(&runtime).unwrap();
    // Model npm's env-node launcher: locating codex alone is insufficient.
    let codex = bin.join("codex");
    fs::write(&codex, b"#!/usr/bin/env node\nfixture\n").unwrap();
    let node = runtime.join("node");
    fs::write(&node, b"#!/bin/sh\n[ -n \"$HOME\" ] || exit 1\n[ -n \"$AZAMI_WORKER_SERVICE_STATE\" ] || exit 2\n[ \"$PWD\" = \"$HOME\" ] || exit 3\n[ \"$2\" = queue ] && [ \"$3\" = --help ] || exit 4\nprintf '%s\\n' '--thread --message'\n").unwrap();
    for file in [&codex, &node] {
        fs::set_permissions(file, fs::Permissions::from_mode(0o700)).unwrap();
    }
    assert!(service_codex(&paths, &plan).await.is_none());
    plan.environment
        .insert("PATH".into(), string(&bin).unwrap());
    assert!(service_codex(&paths, &plan).await.is_none());
    let saved_path = std::env::join_paths([&bin, &runtime])
        .unwrap()
        .into_string()
        .unwrap();
    plan.environment.insert("PATH".into(), saved_path.clone());
    let args = arguments(&paths, &plan).unwrap();
    assert!(args.contains(&format!("PATH={saved_path}")));
    assert!(args.contains(&format!(
        "AZAMI_WORKER_SERVICE_STATE={}",
        paths.state.display()
    )));
    assert_eq!(service_codex(&paths, &plan).await, Some(codex.clone()));
    fs::write(&node, b"#!/bin/sh\nprintf '%s\\n' 'unsupported command'\n").unwrap();
    assert!(service_codex(&paths, &plan).await.is_none());
}

struct NoManager;
impl Manager for NoManager {
    fn inspect(&self, _: &Paths) -> Result<Option<Job>, Error> {
        Ok(None)
    }
    fn action(&self, _: &[String]) -> Result<(), Error> {
        panic!("read-only test must not invoke manager actions")
    }
}

#[tokio::test]
async fn repeat_install_preserves_saved_registration_and_process_state() {
    let (_temp, paths, mut plan) = fixture();
    // These values differ from the invoking shell and do not have to be
    // available for a repeated install.
    plan.config = Some(paths.home.join("missing config.toml"));
    plan.working_directory = paths.home.join("old working directory");
    plan.provider_socket = paths.home.join("unavailable/herdr.sock");
    plan.environment
        .insert("PATH".into(), "/saved/cli path".into());
    {
        let _lock = lock(&paths).unwrap();
        prepare_files(&paths, &plan).unwrap();
    }
    let original_manifest = fs::read(paths.manifest()).unwrap();
    let original_definition = fs::read(&paths.plist).unwrap();
    let command = WorkerCommand::Install {
        executable: None,
        working_directory: None,
    };
    let manager = NoManager;
    let result = apply_action(
        &paths,
        &manager,
        None,
        &command,
        true,
        Language::English,
        Some(OsStr::new("/saved/cli path")),
    )
    .await
    .unwrap();
    assert_eq!(result.plan, Some(plan.clone()));
    assert_eq!(result.pid, None);
    assert!(
        result
            .next_commands
            .iter()
            .any(|command| command == "azami worker restart")
    );
    assert!(matches!(
        apply_action(
            &paths,
            &manager,
            Some(Path::new("/different/config.toml")),
            &command,
            true,
            Language::English,
            Some(OsStr::new("/different/bin")),
        )
        .await,
        Err(Failure::Service(Error::DefinitionConflict))
    ));
    assert!(
        check_install_overrides(
            &plan,
            plan.config.as_deref(),
            Some(&plan.executable),
            Some(&plan.working_directory)
        )
        .is_ok()
    );
    assert!(matches!(
        check_install_overrides(
            &plan,
            None,
            None,
            Some(Path::new("/different/working-directory"))
        ),
        Err(Error::DefinitionConflict)
    ));
    assert_eq!(fs::read(paths.manifest()).unwrap(), original_manifest);
    assert_eq!(fs::read(&paths.plist).unwrap(), original_definition);
}

#[tokio::test]
async fn repeat_install_reports_a_missing_saved_executable_without_changing_registration() {
    let (_temp, paths, mut plan) = fixture();
    plan.executable = paths.home.join("missing/azami");
    {
        let _lock = lock(&paths).unwrap();
        prepare_files(&paths, &plan).unwrap();
    }
    let definition = fs::read(&paths.plist).unwrap();
    let manifest = fs::read(paths.manifest()).unwrap();
    let action = WorkerCommand::Install {
        executable: None,
        working_directory: None,
    };
    let Err(failure) = apply_action(
        &paths,
        &NoManager,
        None,
        &action,
        true,
        Language::English,
        None,
    )
    .await
    else {
        panic!("repeat install must fail while the saved executable is unavailable");
    };
    for language in [Language::English, Language::Japanese] {
        let report = failure.terminal_report(language);
        assert_eq!(report.code, "service_executable_unavailable");
        assert_eq!(report.exit_code, 5);
        assert!(
            report
                .message
                .contains(&plan.executable.display().to_string())
        );
        assert!(report.message.contains("azami worker install"));
        assert!(
            !report
                .next_commands
                .iter()
                .any(|command| command.contains("restart"))
        );
    }
    let observed = status(&paths, &NoManager).await.unwrap();
    assert_eq!(observed.plan.as_ref(), Some(&plan));
    assert!(
        !observed
            .next_commands
            .iter()
            .any(|command| command.contains("restart"))
    );
    assert_eq!(fs::read(&paths.plist).unwrap(), definition);
    assert_eq!(fs::read(paths.manifest()).unwrap(), manifest);
}

#[tokio::test]
async fn missing_codex_is_json_diagnostic_not_registration_failure() {
    let (_temp, paths, mut plan) = fixture();
    plan.environment.insert("PATH".into(), String::new());
    let _lock = lock(&paths).unwrap();
    prepare_files(&paths, &plan).unwrap();
    let result = status(&paths, &NoManager).await.unwrap();
    let json = serde_json::to_value(result).unwrap();
    assert_eq!(json["installed"], true);
    assert_eq!(json["codex_executable"], serde_json::Value::Null);
    assert_eq!(json["codex_delivery"], "unavailable");
    assert_eq!(
        json["codex_repair_commands"],
        serde_json::json!(["azami worker install"])
    );
    for language in [Language::English, Language::Japanese] {
        let message = azami_cli::service_message(language, "codex-unavailable");
        assert!(message.contains("azami worker install"));
        assert!(message.contains("azami worker install"));
    }
}

struct RefreshManager<'a> {
    paths: &'a Paths,
    loaded: Cell<bool>,
    running: Cell<bool>,
    actions: RefCell<Vec<String>>,
}

impl Manager for RefreshManager<'_> {
    fn inspect(&self, paths: &Paths) -> Result<Option<Job>, Error> {
        if !self.loaded.get() {
            return Ok(None);
        }
        let bytes = fs::read(paths.manifest()).unwrap();
        let manifest: Manifest = serde_json::from_slice(&bytes).unwrap();
        Ok(Some(Job {
            path: paths.plist.clone(),
            arguments: arguments(paths, &manifest.plan)?,
            pid: self.running.get().then_some(123),
            state: if self.running.get() {
                "running"
            } else {
                "stopped"
            }
            .into(),
        }))
    }

    fn action(&self, args: &[String]) -> Result<(), Error> {
        self.actions.borrow_mut().push(args[0].clone());
        match args[0].as_str() {
            "kill" | "stop" => self.running.set(false),
            "bootout" => self.loaded.set(false),
            "daemon-reload" => self.loaded.set(self.paths.plist.exists()),
            "bootstrap" | "start" => {
                self.loaded.set(true);
                self.running.set(true);
            }
            action => panic!("unexpected manager action: {action}"),
        }
        Ok(())
    }

    fn enabled(&self, _: &Paths) -> Result<Option<bool>, Error> {
        if self.paths.platform == Platform::Linux {
            let link = self
                .paths
                .plist
                .parent()
                .unwrap()
                .join("default.target.wants")
                .join(&self.paths.label);
            return Ok(Some(link.is_symlink()));
        }
        Ok(Some(true))
    }
}

#[tokio::test]
async fn repeat_install_refreshes_only_path_and_preserves_running_or_stopped_state() {
    let command = WorkerCommand::Install {
        executable: None,
        working_directory: None,
    };
    for platform in [Platform::Mac, Platform::Linux] {
        for running in [false, true] {
            let (_temp, mut paths, mut plan) = fixture();
            paths.platform = platform;
            plan.config = Some(paths.home.join("saved.toml"));
            plan.environment.insert(
                "XDG_RUNTIME_DIR".into(),
                string(&paths.home.join("runtime")).unwrap(),
            );
            {
                let _lock = lock(&paths).unwrap();
                prepare_files(&paths, &plan).unwrap();
            }
            if platform == Platform::Linux {
                let wants = paths.plist.parent().unwrap().join("default.target.wants");
                fs::create_dir(&wants).unwrap();
                std::os::unix::fs::symlink(&paths.plist, wants.join(&paths.label)).unwrap();
            }
            let original = fs::read(&paths.plist).unwrap();
            let manager = RefreshManager {
                paths: &paths,
                loaded: Cell::new(true),
                running: Cell::new(running),
                actions: RefCell::new(Vec::new()),
            };
            let result = apply_action(
                &paths,
                &manager,
                None,
                &command,
                true,
                Language::English,
                Some(OsStr::new("relative:/new/tool bin::/usr/bin")),
            )
            .await
            .unwrap();

            plan.environment
                .insert("PATH".into(), "/new/tool bin:/usr/bin".into());
            assert_eq!(result.plan, Some(plan.clone()));
            assert_eq!(
                fs::read(&paths.plist).unwrap(),
                plist(&paths, &plan).unwrap()
            );
            assert!(
                result
                    .retained_files
                    .iter()
                    .any(|path| fs::read(path).ok().as_ref() == Some(&original))
            );
            assert_eq!(result.pid.is_some(), running);
            assert_eq!(result.enabled, Some(true));
            let actions = manager.actions.borrow();
            assert_eq!(
                actions.iter().any(|action| action
                    == if platform == Platform::Mac {
                        "bootstrap"
                    } else {
                        "start"
                    }),
                running
            );
        }
    }
}
