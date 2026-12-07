use std::fs;

use azami_config::{
    Environment, Execution, FileLayer, FullSuiteError, FullSuiteOrigin, Invocation, Origin,
    ResolveInputs, load_repository_config, load_user_config, resolve,
};
use tempfile::tempdir;

#[test]
fn versioned_user_check_defaults_supply_the_configured_full_suite() {
    let xdg = tempdir().unwrap();
    let path = xdg.path().join("azami/config.toml");
    fs::create_dir(path.parent().unwrap()).unwrap();
    fs::write(
        &path,
        "version = 1\n[shipping.checks]\nselector = 'pick-checks'\nfull_suite = 'all-checks'\n",
    )
    .unwrap();
    let user = load_user_config(Some(xdg.path()), None).unwrap().unwrap();
    let resolved = resolve(
        ResolveInputs {
            execution: Execution::Local(Some(&user)),
            ..ResolveInputs::default()
        },
        &Environment::default(),
        &Invocation::default(),
    )
    .unwrap();

    let suite = resolved
        .workflow
        .required_full_suite(Some("registered"))
        .unwrap();
    assert_eq!(suite.entry_point, "all-checks");
    assert_eq!(
        suite.origin,
        FullSuiteOrigin::Configured(Origin::File(FileLayer::User, &path))
    );

    fs::write(
        &path,
        "version = 1\n[shipping.checks]\nselector = 'pick-checks'\nrules = []\n",
    )
    .unwrap();
    assert!(load_user_config(Some(xdg.path()), None).is_err());
}

#[test]
fn falls_back_to_the_registered_suite_after_check_selection_is_replaced() {
    let repo = tempdir().unwrap();
    let xdg = tempdir().unwrap();
    let user_path = xdg.path().join("azami/config.toml");
    fs::create_dir(user_path.parent().unwrap()).unwrap();
    fs::write(
        &user_path,
        "version = 1\n[shipping.checks]\nfull_suite = 'user-checks'\n",
    )
    .unwrap();
    fs::write(
        repo.path().join(".azami.toml"),
        "version = 1\n[shipping.checks]\nselector = 'repo-checks'\n",
    )
    .unwrap();
    let user = load_user_config(Some(xdg.path()), None).unwrap().unwrap();
    let repository = load_repository_config(repo.path()).unwrap().unwrap();

    let resolved = resolve(
        ResolveInputs {
            execution: Execution::Local(Some(&user)),
            repository: Some(&repository),
            ..ResolveInputs::default()
        },
        &Environment::default(),
        &Invocation::default(),
    )
    .unwrap();
    let suite = resolved
        .workflow
        .required_full_suite(Some("registered"))
        .unwrap();
    assert_eq!(suite.entry_point, "registered");
    assert_eq!(suite.origin, FullSuiteOrigin::RepositoryRegistration);
    for registration in [None, Some("  ")] {
        assert_eq!(
            resolved
                .workflow
                .required_full_suite(registration)
                .unwrap_err(),
            FullSuiteError::Missing
        );
    }
}

#[test]
fn explicitly_blank_full_suite_is_an_error_even_with_a_registry_entry() {
    let repo = tempdir().unwrap();
    let path = repo.path().join(".azami.toml");
    fs::write(&path, "version = 1\n[shipping.checks]\nfull_suite = '  '\n").unwrap();
    let repository = load_repository_config(repo.path()).unwrap().unwrap();
    let resolved = resolve(
        ResolveInputs {
            repository: Some(&repository),
            ..ResolveInputs::default()
        },
        &Environment::default(),
        &Invocation::default(),
    )
    .unwrap();
    assert_eq!(
        resolved
            .workflow
            .required_full_suite(Some("registered"))
            .unwrap_err(),
        FullSuiteError::BlankConfigured(Origin::File(FileLayer::Repository, &path))
    );
}

#[test]
fn absent_selection_can_still_require_a_registered_full_suite() {
    let resolved = resolve(
        ResolveInputs::default(),
        &Environment::default(),
        &Invocation::default(),
    )
    .unwrap();
    assert!(resolved.workflow.check_mode.is_none());
    let suite = resolved
        .workflow
        .required_full_suite(Some("registered"))
        .unwrap();
    assert_eq!(suite.entry_point, "registered");
    assert_eq!(suite.origin, FullSuiteOrigin::RepositoryRegistration);
    assert_eq!(
        resolved.workflow.required_full_suite(None).unwrap_err(),
        FullSuiteError::Missing
    );
}
