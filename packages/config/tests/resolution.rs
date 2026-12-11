use std::{fs, path::PathBuf};

use azami_config::{
    CheckMode, ConfigFile, Environment, Execution, FileLayer, Guidance, Invocation, LanguagePolicy,
    Origin, ResolveInputs, ServerDefaults, ShippingDefaults, WorkflowOptions,
    load_repository_config, load_system_config, load_user_config, resolve,
};
use tempfile::tempdir;

#[test]
fn resolves_personal_and_operational_values_with_declared_sources() {
    let dir = tempdir().unwrap();
    let system_path = dir.path().join("system.toml");
    let user_path = dir.path().join("azami/config.toml");
    fs::create_dir(user_path.parent().unwrap()).unwrap();
    fs::write(
        &system_path,
        "version = 1\nserver_url = 'https://system.example'\n[client]\nunary_deadline_ms = 1000\n",
    )
    .unwrap();
    fs::write(
        &user_path,
        "version = 1\nlang = 'ja'\nserver_url = 'https://user.example'\n[client]\nunary_deadline_ms = 2000\n",
    )
    .unwrap();
    let system = load_system_config(&system_path).unwrap().unwrap();
    let user = load_user_config(Some(dir.path()), None).unwrap().unwrap();
    let environment = Environment::capture(|key| match key {
        "AZAMI_LANG" => Some("en".into()),
        "AZAMI_SERVER_URL" => Some("https://env.example".into()),
        key => panic!("unexpected environment lookup: {key}"),
    });
    let invocation = Invocation {
        lang: Some("ja-JP".into()),
        server_url: Some("https://option.example".into()),
        unary_deadline_ms: 3000.try_into().ok(),
        ..Invocation::default()
    };
    let inputs = ResolveInputs {
        system: Some(&system),
        execution: Execution::Local(Some(&user)),
        ..ResolveInputs::default()
    };

    let resolved = resolve(inputs, &environment, &invocation).unwrap();
    assert_eq!(
        resolved.lang.as_ref().unwrap().origin,
        Origin::Option("--lang")
    );
    assert_eq!(resolved.non_replayable_unary_deadline_ms().get(), 3000);
    assert_eq!(
        resolved.server_url.unwrap().value.as_str(),
        "https://option.example/"
    );
    assert_eq!(resolved.unary_deadline_ms.value.get(), 3000);
    assert_eq!(resolved.delivery_deadline_ms.value.get(), 30_000);
    assert_eq!(resolved.delivery_deadline_ms.origin, Origin::Default);

    let resolved = resolve(inputs, &environment, &Invocation::default()).unwrap();
    assert_eq!(
        resolved.lang.as_ref().unwrap().origin,
        Origin::Environment("AZAMI_LANG")
    );
    assert_eq!(resolved.non_replayable_unary_deadline_ms().get(), 2000);
    assert_eq!(
        resolved.server_url.unwrap().origin,
        Origin::Environment("AZAMI_SERVER_URL")
    );
    assert_eq!(resolved.unary_deadline_ms.value.get(), 2000);

    let resolved = resolve(inputs, &Environment::default(), &Invocation::default()).unwrap();
    assert_eq!(resolved.lang.as_ref().unwrap().value, "ja");
    assert_eq!(
        resolved.server_url.unwrap().origin,
        Origin::File(FileLayer::User, &user_path),
    );
    let resolved = resolve(
        ResolveInputs {
            execution: Execution::Local(None),
            ..inputs
        },
        &Environment::default(),
        &Invocation::default(),
    )
    .unwrap();
    assert_eq!(resolved.unary_deadline_ms.value.get(), 1000);
    assert_eq!(resolved.non_replayable_unary_deadline_ms().get(), 1000);
    assert_eq!(
        resolved.server_url.unwrap().origin,
        Origin::File(FileLayer::System, &system_path)
    );
    assert!(resolved.lang.is_none());
}

#[test]
fn reports_a_bad_winning_environment_source_without_exposing_its_value() {
    let environment = Environment::capture(|name| {
        (name == "AZAMI_SERVER_URL").then(|| "https://user:private-example@example.org".into())
    });
    let error = resolve(
        ResolveInputs::default(),
        &environment,
        &Invocation::default(),
    )
    .unwrap_err();
    assert_eq!(error.origin, Origin::Environment("AZAMI_SERVER_URL"));
    assert!(!error.to_string().contains("private-example"));
    assert!(!format!("{error:?}").contains("private-example"));

    let invocation = Invocation {
        server_url: Some("https://safe.example".into()),
        ..Invocation::default()
    };
    assert!(resolve(ResolveInputs::default(), &environment, &invocation).is_ok());
}

#[test]
fn applies_workflow_precedence_and_retains_provenance_per_role() {
    let repo = tempdir().unwrap();
    fs::write(
        repo.path().join(".azami.toml"),
        "version = 1\n[language]\ncommunication = 'ja'\nartifact = 'en'\n[formation]\ndefinition = 'formation.toml'\n[guidance.roles]\nwriter = 'writer.md'\nshipper = 'old.md'\n[shipping]\nautomatic = false\n[shipping.review.required_by_change_type]\ndocs = true\n[shipping.checks]\nselector = 'verify'\nfull_suite = 'all'\n",
    ).unwrap();
    let repository = load_repository_config(repo.path()).unwrap().unwrap();
    let formation = ConfigFile {
        path: repo.path().join("formation.toml"),
        settings: WorkflowOptions {
            language: LanguagePolicy {
                communication: Some("en".into()),
                artifact: None,
            },
            guidance: Guidance {
                roles: [("shipper".into(), PathBuf::from("updated.md"))].into(),
                ..Guidance::default()
            },
            ..WorkflowOptions::default()
        },
    };
    let invocation = Invocation {
        workflow: WorkflowOptions {
            language: LanguagePolicy {
                communication: Some("ja".into()),
                artifact: None,
            },
            shipping: ShippingDefaults {
                automatic: Some(true),
                checks: None,
            },
            ..WorkflowOptions::default()
        },
        ..Invocation::default()
    };
    let resolved = resolve(
        ResolveInputs {
            repository: Some(&repository),
            formation: Some(&formation),
            ..ResolveInputs::default()
        },
        &Environment::default(),
        &invocation,
    )
    .unwrap();
    let workflow = resolved.workflow;
    assert_eq!(
        workflow.communication.unwrap().origin,
        Origin::Option("language.communication")
    );
    assert_eq!(workflow.artifact.unwrap().value, "en");
    assert_eq!(
        workflow.definition.unwrap().value,
        PathBuf::from("formation.toml")
    );
    assert_eq!(
        workflow.roles["writer"].origin,
        Origin::File(FileLayer::Repository, &repository.path)
    );
    assert_eq!(
        workflow.roles["shipper"].origin,
        Origin::File(FileLayer::Formation, &formation.path)
    );
    assert!(workflow.automatic.value);
    assert!(workflow.required_review["docs"].value);
    assert!(
        matches!(workflow.check_mode.unwrap().value, CheckMode::Selector(name) if name == "verify")
    );
    assert_eq!(workflow.full_suite.unwrap().value, "all");
}

#[test]
fn deployment_workflow_has_its_own_scope_and_checks_replace_as_a_group() {
    let dir = tempdir().unwrap();
    let system_path = dir.path().join("system.toml");
    fs::write(
        &system_path,
        "version = 1\n[shipping]\nautomatic = false\n[shipping.checks]\nselector = 'system'\nfull_suite = 'system-all'\n",
    ).unwrap();
    let system = load_system_config(&system_path).unwrap().unwrap();
    let deployment = ConfigFile {
        path: dir.path().join("deployment.toml"),
        settings: ServerDefaults {
            shipping: ShippingDefaults {
                automatic: Some(true),
                checks: Some(azami_config::CheckSelection {
                    mode: Some(CheckMode::Selector("deployment".into())),
                    full_suite: None,
                }),
            },
            allow_herdr: Some(true),
            locked_keys: vec!["shipping.automatic".into()],
        },
    };
    let invocation = Invocation {
        lang: Some("ja".into()),
        ..Invocation::default()
    };
    let resolved = resolve(
        ResolveInputs {
            system: Some(&system),
            execution: Execution::Server(Some(&deployment)),
            ..ResolveInputs::default()
        },
        &Environment::default(),
        &invocation,
    )
    .unwrap();
    assert!(resolved.lang.is_none());
    assert!(resolved.allow_herdr.value);
    assert!(resolved.workflow.automatic.value);
    assert_eq!(
        resolved.workflow.locked_keys.unwrap().origin,
        Origin::File(FileLayer::Deployment, &deployment.path),
    );
    assert_eq!(
        resolved.workflow.automatic.origin,
        Origin::File(FileLayer::Deployment, &deployment.path)
    );
    assert!(resolved.workflow.full_suite.is_none());
    assert!(
        matches!(resolved.workflow.check_mode.unwrap().value, CheckMode::Selector(name) if name == "deployment")
    );

    let resolved = resolve(
        ResolveInputs::default(),
        &Environment::default(),
        &Invocation::default(),
    )
    .unwrap();
    assert!(!resolved.allow_herdr.value);
    assert!(!resolved.workflow.automatic.value);
    assert_eq!(resolved.unary_deadline_ms.value.get(), 30_000);
    assert_eq!(resolved.non_replayable_unary_deadline_ms().get(), 10_000);
}

#[test]
fn system_files_refuse_personal_display_preferences_and_locks() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("system.toml");
    for source in [
        "version = 1\nlang = 'ja'\n",
        "version = 1\n[policy]\nlocked_keys = []\n",
    ] {
        fs::write(&path, source).unwrap();
        assert!(load_system_config(&path).is_err());
    }
}

#[test]
fn blank_presentation_overrides_leave_fallback_available() {
    let environment = Environment::capture(|name| (name == "AZAMI_LANG").then(|| "".into()));
    let invocation = Invocation {
        lang: Some(" ".into()),
        ..Invocation::default()
    };
    let resolved = resolve(ResolveInputs::default(), &environment, &invocation).unwrap();
    assert!(resolved.lang.is_none());
}

#[test]
fn invalid_explicit_origin_overrides_valid_environment() {
    let environment = Environment::capture(|name| {
        (name == "AZAMI_SERVER_URL").then(|| "https://env.example".into())
    });
    let invocation = Invocation {
        server_url: Some("https://example.org/private-example".into()),
        ..Invocation::default()
    };
    let error = resolve(ResolveInputs::default(), &environment, &invocation).unwrap_err();
    assert_eq!(error.origin, Origin::Option("--server-url"));
    assert!(!error.to_string().contains("private-example"));
}

#[test]
fn resolves_only_origins_supported_by_the_client_transport() {
    for origin in [
        "http://localhost:7420",
        "http://127.1:7420",
        "https://example.org:0",
    ] {
        let invocation = Invocation {
            server_url: Some(origin.into()),
            ..Invocation::default()
        };
        let error = resolve(
            ResolveInputs::default(),
            &Environment::default(),
            &invocation,
        )
        .expect_err("the winning option must be connectable");
        assert_eq!(error.origin, Origin::Option("--server-url"));
        assert!(!error.to_string().contains(origin));
    }

    for origin in [
        "http://127.0.0.1:7420",
        "http://[::1]:7420",
        "https://example.org",
        "https://例え.example",
    ] {
        let invocation = Invocation {
            server_url: Some(origin.into()),
            ..Invocation::default()
        };
        let settings = resolve(
            ResolveInputs::default(),
            &Environment::default(),
            &invocation,
        )
        .expect("the winning option is supported");
        assert_eq!(
            settings.server_url.unwrap().origin,
            Origin::Option("--server-url")
        );
    }
}
