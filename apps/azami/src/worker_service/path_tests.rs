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

#[test]
fn repeat_install_keeps_legacy_path_but_rejects_other_plan_changes() {
    let (_temp, paths, saved) = fixture();
    let mut proposed = saved.clone();
    proposed
        .environment
        .insert("PATH".into(), "/different/bin".into());
    keep_saved_path(&mut proposed, &saved).unwrap();
    assert_eq!(proposed, saved);
    assert_eq!(
        plist(&paths, &proposed).unwrap(),
        plist(&paths, &saved).unwrap()
    );
    proposed.provider_socket = paths.home.join("different.sock");
    assert!(matches!(
        keep_saved_path(&mut proposed, &saved),
        Err(Error::DefinitionConflict)
    ));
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

#[test]
fn minimal_path_registration_remains_owned_and_unchanged() {
    let (_temp, paths, plan) = fixture();
    let _lock = lock(&paths).unwrap();
    prepare_files(&paths, &plan).unwrap();
    let original = fs::read(paths.manifest()).unwrap();
    let saved = owned(&paths, &NoManager).unwrap().0.unwrap().plan;
    let mut proposed = saved.clone();
    proposed
        .environment
        .insert("PATH".into(), "/different/bin".into());
    keep_saved_path(&mut proposed, &saved).unwrap();
    assert_eq!(proposed.environment["PATH"], MINIMAL_PATH);
    assert_eq!(fs::read(paths.manifest()).unwrap(), original);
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
    assert_eq!(json["codex_repair_commands"][0], "azami worker uninstall");
    assert_eq!(json["codex_repair_commands"][1], "azami worker install");
    for language in [Language::English, Language::Japanese] {
        let message = azami_cli::service_message(language, "codex-unavailable");
        assert!(message.contains("azami worker uninstall"));
        assert!(message.contains("azami worker install"));
    }
}
