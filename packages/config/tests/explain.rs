use std::{fs, path::PathBuf};

use azami_config::{
    ConfigFile, Environment, Execution, Invocation, LanguagePolicy, Origin, ResolveInputs,
    Resolved, WorkflowOptions, load_repository_config, load_user_config, resolve,
};
use tempfile::tempdir;
use toml::Value;
use url::Url;

#[test]
fn serializes_public_values_with_registered_source_names() {
    let xdg = tempdir().unwrap();
    let path = xdg.path().join("azami/config.toml");
    fs::create_dir(path.parent().unwrap()).unwrap();
    fs::write(
        &path,
        "version = 1\nlang = 'en'\nserver_url = 'https://example.org'\n[language]\nartifact = 'en'\n[shipping]\nautomatic = false\n",
    )
    .unwrap();
    let user = load_user_config(Some(xdg.path()), None).unwrap().unwrap();
    let env = Environment::capture(|name| (name == "AZAMI_LANG").then(|| "ja".into()));
    let mut invocation = Invocation::default();
    invocation.workflow.shipping.automatic = Some(true);
    invocation
        .workflow
        .guidance
        .roles
        .insert("shipper".into(), PathBuf::from("docs/shipper.md"));
    let resolved = resolve(
        ResolveInputs {
            execution: Execution::Local(Some(&user)),
            ..ResolveInputs::default()
        },
        &env,
        &invocation,
    )
    .unwrap();

    let report = Value::try_from(resolved.explain()).unwrap();
    let settings = &report["settings"];
    assert_eq!(settings["lang"]["value"].as_str(), Some("ja"));
    assert_eq!(
        settings["lang"]["source"]["kind"].as_str(),
        Some("environment")
    );
    assert_eq!(
        settings["lang"]["source"]["identifier"].as_str(),
        Some("AZAMI_LANG")
    );
    assert_eq!(
        settings["server_url"]["source"]["kind"].as_str(),
        Some("file")
    );
    assert_eq!(
        settings["server_url"]["source"]["path"].as_str(),
        path.to_str()
    );
    assert_eq!(
        settings["language.artifact"]["source"]["kind"].as_str(),
        Some("global")
    );
    assert_eq!(
        settings["language.artifact"]["source"]["layer"].as_str(),
        Some("user")
    );
    assert_eq!(
        settings["client.unary_deadline_ms"]["value"].as_integer(),
        Some(30_000)
    );
    assert_eq!(
        settings["client.unary_deadline_ms"]["source"]["kind"].as_str(),
        Some("default")
    );
    assert_eq!(
        settings["shipping.automatic"]["value"].as_bool(),
        Some(true)
    );
    assert_eq!(
        settings["shipping.automatic"]["source"]["identifier"].as_str(),
        Some("shipping.automatic")
    );
    assert_eq!(
        settings["guidance.roles.shipper"]["source"]["identifier"].as_str(),
        Some("guidance.roles.shipper")
    );
}

#[test]
fn explains_workflow_sources_and_locks_separately() {
    let root = tempdir().unwrap();
    let repository_path = root.path().join(".azami.toml");
    fs::write(
        &repository_path,
        "version = 1\n[shipping.review.required_by_change_type]\ndocs = true\n[[shipping.checks.rules]]\npaths = ['docs/**']\nchecks = ['docs-check']\n",
    )
    .unwrap();
    let repo = load_repository_config(root.path()).unwrap().unwrap();
    let formation_path = root.path().join("formation.toml");
    let formation = ConfigFile {
        path: formation_path,
        settings: WorkflowOptions {
            language: LanguagePolicy {
                communication: Some("ja".into()),
                artifact: None,
            },
            ..WorkflowOptions::default()
        },
    };
    let user_path = root.path().join("xdg/azami/config.toml");
    fs::create_dir_all(user_path.parent().unwrap()).unwrap();
    fs::write(
        &user_path,
        "version = 1\n[shipping]\nautomatic = false\n[policy]\nlocked_keys = ['shipping.automatic']\n",
    )
    .unwrap();
    let user = load_user_config(Some(&root.path().join("xdg")), None)
        .unwrap()
        .unwrap();
    let resolved = resolve(
        ResolveInputs {
            execution: Execution::Local(Some(&user)),
            repository: Some(&repo),
            formation: Some(&formation),
            ..ResolveInputs::default()
        },
        &Environment::default(),
        &Invocation::default(),
    )
    .unwrap();
    let report = Value::try_from(resolved.explain()).unwrap();
    let settings = &report["settings"];
    assert_eq!(
        settings["shipping.automatic"]["value"].as_bool(),
        Some(false)
    );
    assert_eq!(
        settings["shipping.automatic"]["source"]["kind"].as_str(),
        Some("global")
    );
    assert_eq!(
        settings["shipping.automatic"]["source"]["layer"].as_str(),
        Some("user")
    );
    assert_eq!(
        settings["shipping.review.required_by_change_type.docs"]["source"]["kind"].as_str(),
        Some("repository")
    );
    assert_eq!(
        settings["language.communication"]["source"]["kind"].as_str(),
        Some("formation")
    );
    let rule = &settings["shipping.checks.rules"]["value"][0];
    assert_eq!(rule["paths"][0].as_str(), Some("docs/**"));
    assert_eq!(rule["checks"][0].as_str(), Some("docs-check"));
    let lock = &report["locks"][0];
    assert_eq!(lock["key"].as_str(), Some("shipping.automatic"));
    assert_eq!(lock["source"]["kind"].as_str(), Some("lock"));
    assert_eq!(lock["source"]["layer"].as_str(), Some("user"));
    assert_eq!(lock["source"]["path"].as_str(), user.path.to_str());
}

#[test]
fn omits_credentials_and_their_sources_from_serialization() {
    let mut resolved = resolve(
        ResolveInputs::default(),
        &Environment::default(),
        &Invocation::default(),
    )
    .unwrap();
    resolved.server_url = Some(Resolved {
        value: Url::parse("https://user:private-example@example.org").unwrap(),
        origin: Origin::Environment("PRIVATE_EXAMPLE_ORIGIN"),
    });
    let report = Value::try_from(resolved.explain()).unwrap();
    let rendered = report.to_string();
    assert!(report["settings"].get("server_url").is_none());
    assert!(!rendered.contains("private-example"));
    assert!(!rendered.contains("PRIVATE_EXAMPLE_ORIGIN"));
}
