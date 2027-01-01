use super::*;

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
    // Starting the service validates its receipt socket under this home.
    let temp = tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in("/tmp")
        .unwrap();
    let home = fs::canonicalize(temp.path()).unwrap();
    let paths = Paths::linux(home.clone(), nix::unistd::Uid::effective().as_raw());
    let plan = Plan {
        executable: "/bin/sh".into(),
        config: None,
        working_directory: home.clone(),
        provider_socket: Some(home.join("herdr.sock")),
        provider_source: "default".into(),
        interactive: false,
        environment: BTreeMap::from([
            ("HOME".into(), string(&home).unwrap()),
            ("PATH".into(), MINIMAL_PATH.into()),
        ]),
    };
    (temp, paths, plan)
}

/// A missed deadline looks the same as a missing Codex, so allow more than the product does.
async fn resolve(paths: &Paths, plan: &Plan) -> Option<PathBuf> {
    service_codex_until(paths, plan, Instant::now() + Duration::from_secs(20)).await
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
    crate::executable_fixture::write_executable(&codex, b"#!/usr/bin/env node\nfixture\n", 0o700);
    let node = runtime.join("node");
    crate::executable_fixture::write_executable(&node, b"#!/bin/sh\n[ -n \"$HOME\" ] || exit 1\n[ -n \"$AZAMI_WORKER_SERVICE_STATE\" ] || exit 2\n[ \"$PWD\" = \"$HOME\" ] || exit 3\n[ \"$2\" = queue ] && [ \"$3\" = --help ] || exit 4\nprintf '%s\\n' '--thread --message'\n", 0o700);
    assert!(resolve(&paths, &plan).await.is_none());
    plan.environment
        .insert("PATH".into(), string(&bin).unwrap());
    assert!(resolve(&paths, &plan).await.is_none());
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
    assert_eq!(resolve(&paths, &plan).await, Some(codex.clone()));
    crate::executable_fixture::write_executable(
        &node,
        b"#!/bin/sh\nprintf '%s\\n' 'unsupported command'\n",
        0o700,
    );
    assert!(resolve(&paths, &plan).await.is_none());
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

#[test]
fn external_configuration_ancestor_owned_by_another_user_requires_admin_or_relocation() {
    let (_temporary, mut paths, _) = fixture();
    // Model a different caller without changing ownership or touching system directories.
    let external = paths.home.join("shared");
    fs::create_dir(&external).unwrap();
    fs::set_permissions(&external, fs::Permissions::from_mode(0o770)).unwrap();
    paths.uid = paths.uid.wrapping_add(1);
    paths.home = paths.home.join("absent-home");
    paths.state = paths.home.join("state");
    paths.plist = external.join("systemd/user/azami-worker.service");

    let error = Failure::Service(validate_paths(&paths).unwrap_err());
    for (language, existing_unit, new_unit) in [
        (
            Language::English,
            "If the Worker unit is already registered, ask the administrator to check the existing path.",
            "If no unit is registered, set XDG_CONFIG_HOME",
        ),
        (
            Language::Japanese,
            "Worker のユニットが登録済みなら、既存のパスを管理者に確認してもらってください。",
            "ユニットが未登録なら、自分が所有する信頼できるディレクトリを絶対パスで XDG_CONFIG_HOME に指定してください。",
        ),
    ] {
        let report = error.terminal_report(language);
        assert_eq!(report.code, "service_configuration_ancestor_unsafe");
        assert!(report.message.contains(&*external.to_string_lossy()));
        assert!(report.message.contains(existing_unit));
        assert!(report.message.contains(new_unit));
        assert!(!report.message.contains("chmod"));
    }
    assert_eq!(fs::metadata(&external).unwrap().mode() & 0o777, 0o770);
}

#[test]
fn worker_state_directory_requires_owner_only_permissions() {
    use std::os::unix::fs::DirBuilderExt as _;

    let (_temporary, paths, _) = fixture();
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&paths.state)
        .unwrap();
    fs::set_permissions(&paths.state, fs::Permissions::from_mode(0o775)).unwrap();

    let error = Failure::Service(validate_paths(&paths).unwrap_err());
    for (language, privacy) in [
        (Language::English, "owner-only"),
        (Language::Japanese, "所有者専用"),
    ] {
        let report = error.terminal_report(language);
        assert_eq!(report.code, "service_directory_not_private");
        assert!(report.message.contains(&*paths.state.to_string_lossy()));
        assert!(report.message.contains(privacy));
        assert!(report.message.contains("0700"));
        assert!(!report.message.contains("chmod go-w"));
    }
    fs::set_permissions(&paths.state, fs::Permissions::from_mode(0o700)).unwrap();
    validate_paths(&paths).unwrap();
}

#[tokio::test]
async fn repeat_install_preserves_saved_registration_and_process_state() {
    let (_temp, paths, mut plan) = fixture();
    // These values differ from the invoking shell and do not have to be
    // available for a repeated install.
    plan.config = Some(paths.home.join("missing config.toml"));
    plan.working_directory = paths.home.join("old working directory");
    plan.provider_socket = Some(paths.home.join("unavailable/herdr.sock"));
    plan.environment
        .insert("PATH".into(), "/saved/cli path".into());
    {
        let _lock = lock(&paths).unwrap();
        prepare_files(&paths, &plan).unwrap();
    }
    let original_manifest = fs::read(paths.manifest()).unwrap();
    let original_definition = fs::read(&paths.plist).unwrap();
    let command = WorkerAction::Install {
        executable: None,
        working_directory: None,
    };
    let manager = NoManager;
    let result = apply_action(
        &paths,
        &manager,
        None,
        &command,
        Some((true, Language::English)),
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
            Some((true, Language::English)),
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
    let action = WorkerAction::Install {
        executable: None,
        working_directory: None,
    };
    let Err(failure) = apply_action(
        &paths,
        &NoManager,
        None,
        &action,
        Some((true, Language::English)),
        Some(OsStr::new(MINIMAL_PATH)),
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
        assert!(report.message.contains("azami node add SERVER"));
        assert!(
            !report
                .next_commands
                .iter()
                .any(|command| command.contains("restart"))
        );
    }
    let observed = status(&paths, &NoManager).await.unwrap();
    assert_eq!(read_manifest(&paths).unwrap().unwrap().plan, plan);
    let visible = observed.plan.as_ref().unwrap();
    assert_eq!(visible.executable, plan.executable);
    assert_eq!(visible.config, plan.config);
    assert_eq!(visible.working_directory, plan.working_directory);
    assert_eq!(
        visible.environment.get("PATH"),
        plan.environment.get("PATH")
    );
    assert!(visible.provider_socket.is_none());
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
        serde_json::json!(["azami node add SERVER"])
    );
    let english = azami_cli::service_message(Language::English, "codex-unavailable");
    let japanese = azami_cli::service_message(Language::Japanese, "codex-unavailable");
    assert!(english.contains("Registration can continue. Codex windows opened as usual will not receive deliveries. On macOS and Linux, windows opened with azami agent create codex still will."));
    assert!(japanese.contains("登録は続けられます。普段どおりに開いた Codex の窓へは届きません。Mac と Linux では、azami agent create codex で開いた窓には届きます。"));
    assert!(english.ends_with(
        "Make codex and its dependencies available on PATH, then run azami node add SERVER."
    ));
    assert!(japanese.ends_with("codex と必要な実行ファイルを PATH で使えるようにして、azami node add SERVER を実行してください。"));
}

struct ExistingJob(Job);

impl Manager for ExistingJob {
    fn inspect(&self, _: &Paths) -> Result<Option<Job>, Error> {
        Ok(Some(self.0.clone()))
    }

    fn action(&self, _: &[String]) -> Result<(), Error> {
        panic!("saving PATH must not use the service manager to change the job")
    }
}

#[tokio::test]
async fn repeat_install_saves_path_atomically_for_the_next_start() {
    let command = WorkerAction::Install {
        executable: None,
        working_directory: None,
    };
    for platform in [Platform::Mac, Platform::Linux] {
        for running in [false, true] {
            let (_temp, mut paths, mut plan) = fixture();
            paths.platform = platform;
            set_adapter(&mut plan, None, "default").unwrap();
            plan.config = Some(paths.home.join("saved.toml"));
            plan.environment.insert(
                "XDG_RUNTIME_DIR".into(),
                string(&paths.home.join("runtime")).unwrap(),
            );
            {
                let _lock = lock(&paths).unwrap();
                prepare_files(&paths, &plan).unwrap();
            }
            let definition = fs::read(&paths.plist).unwrap();
            let original = fs::read(paths.manifest()).unwrap();
            let manager = ExistingJob(Job {
                path: paths.plist.clone(),
                arguments: arguments(&paths, &plan).unwrap(),
                pid: running.then_some(123),
                state: if running { "running" } else { "stopped" }.into(),
            });
            let attempt = |path| {
                apply_action(
                    &paths,
                    &manager,
                    None,
                    &command,
                    Some((true, Language::English)),
                    path,
                )
            };

            for path in [None, Some(OsStr::new("relative::./bin:/bad\npath"))] {
                let Err(error) = attempt(path).await else {
                    panic!("install must refuse PATH without usable absolute entries");
                };
                assert!(matches!(error, Failure::Service(Error::WorkerPathEmpty)));
                let report = error.terminal_report(Language::English);
                assert_eq!(report.code, "service_worker_path_empty");
                assert_eq!(report.exit_code, 5);
                assert!(!report.retry_safe);
                assert_eq!(report.next_commands, ["azami node add SERVER"]);
                assert_eq!(fs::read(paths.manifest()).unwrap(), original);
                assert_eq!(fs::read(&paths.plist).unwrap(), definition);
            }

            // A process dying before rename leaves a sibling temporary file.
            let mut interrupted = tempfile::NamedTempFile::new_in(&paths.state).unwrap();
            interrupted.write_all(b"{").unwrap();
            assert_eq!(
                load_host_plan(
                    &paths,
                    |key| plan.environment.get(key).map(Into::into),
                    |_| panic!("adapter should keep its settings"),
                )
                .unwrap()
                .environment,
                plan.environment
            );

            let new_path = Some(OsStr::new("relative:/new/tool bin::/usr/bin"));
            let result = attempt(new_path).await.unwrap();
            assert!(result.path_updated);
            assert_eq!(result.pid, manager.0.pid);
            plan.environment
                .insert("PATH".into(), "/new/tool bin:/usr/bin".into());
            assert_eq!(result.plan, Some(plan.clone()));
            assert_eq!(
                load_host_plan(
                    &paths,
                    |key| plan.environment.get(key).map(Into::into),
                    |_| panic!("adapter should keep its settings"),
                )
                .unwrap()
                .environment,
                plan.environment
            );

            // If the save finished but the caller lost the answer, the same
            // operation sees the published value without rewriting the unit.
            let published = fs::read(paths.manifest()).unwrap();
            let retry = attempt(new_path).await.unwrap();
            assert!(!retry.path_updated);
            assert_eq!(retry.pid, manager.0.pid);
            assert_eq!(fs::read(paths.manifest()).unwrap(), published);
            assert_eq!(fs::read(&paths.plist).unwrap(), definition);
        }
    }
}

#[tokio::test]
async fn install_recovers_missing_definition_with_saved_adapter() {
    struct RecoveryManager<'a> {
        paths: &'a Paths,
        job: std::cell::RefCell<Option<Job>>,
    }

    impl Manager for RecoveryManager<'_> {
        fn inspect(&self, _: &Paths) -> Result<Option<Job>, Error> {
            Ok(self.job.borrow().clone())
        }

        fn action(&self, args: &[String]) -> Result<(), Error> {
            let running = match args[0].as_str() {
                "daemon-reload" => false,
                "start" => true,
                action => panic!("unexpected manager action: {action}"),
            };
            let saved = read_manifest(self.paths)?.unwrap();
            *self.job.borrow_mut() = Some(Job {
                path: self.paths.plist.clone(),
                arguments: arguments(self.paths, &saved.plan)?,
                pid: running.then_some(std::process::id()),
                state: if running { "running" } else { "stopped" }.into(),
            });
            Ok(())
        }
    }

    for (had_socket, install_path) in [
        (false, MINIMAL_PATH),
        (true, MINIMAL_PATH),
        (true, "/new/bin:/usr/bin"),
    ] {
        let (_temp, paths, mut previous) = fixture();
        previous.environment.insert(
            "XDG_RUNTIME_DIR".into(),
            string(&paths.home.join("runtime")).unwrap(),
        );
        let endpoint = if had_socket {
            previous.provider_socket.clone()
        } else {
            None
        };
        set_adapter(&mut previous, endpoint, "plugin").unwrap();
        if had_socket && cfg!(feature = "bundled-herdr") {
            let registration = azami_config::user_config_path(None, Some(&paths.home)).unwrap();
            azami_config::prepare_worker_adapter(&registration, "herdr", true, None).unwrap()()
                .unwrap();
            #[cfg(feature = "bundled-herdr")]
            herdr_registration::register(&paths.home.join(".config"));
        }
        {
            let _lock = lock(&paths).unwrap();
            prepare_files(&paths, &previous).unwrap();
        }
        fs::remove_file(&paths.plist).unwrap();
        let manager = RecoveryManager {
            paths: &paths,
            job: std::cell::RefCell::new(None),
        };
        let result = apply_action(
            &paths,
            &manager,
            None,
            &WorkerAction::Install {
                executable: None,
                working_directory: None,
            },
            None,
            Some(OsStr::new(install_path)),
        )
        .await;
        if had_socket && cfg!(feature = "bundled-herdr") {
            assert!(matches!(
                result,
                Err(Failure::Service(Error::ProviderUnavailable))
            ));
            assert_eq!(read_manifest(&paths).unwrap().unwrap().plan, previous);
            assert!(!paths.plist.exists());
            assert!(manager.job.borrow().is_none());
            continue;
        }

        let result = result.unwrap();
        let saved = read_manifest(&paths).unwrap().unwrap();
        assert_eq!(result.plan.as_ref(), Some(&saved.worker_plan()));
        assert_eq!(saved.plan.provider_socket, None);
        assert!(
            !saved
                .plan
                .environment
                .contains_key(WORKER_PROVIDER_SOCKET_ENV)
        );
        assert_eq!(saved.plan.environment.get(ADAPTER_DISABLED).unwrap(), "1");
        assert_eq!(saved.plan.environment["PATH"], MINIMAL_PATH);
        assert_eq!(
            saved.worker_path.as_deref(),
            (install_path != MINIMAL_PATH).then_some(install_path)
        );
        assert_eq!(saved.plan.executable, previous.executable);
        assert_eq!(saved.plan.working_directory, previous.working_directory);
        assert_eq!(
            fs::read(&paths.plist).unwrap(),
            plist(&paths, &saved.plan).unwrap()
        );
        assert_eq!(result.pid, Some(std::process::id()));
    }
}
