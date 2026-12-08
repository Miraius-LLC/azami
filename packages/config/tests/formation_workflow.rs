use std::path::Path;

use azami_config::{
    CheckMode, ConfigError, Environment, FileLayer, InvalidConfig, Invocation, Origin,
    ResolveInputs, load_repository_config, parse_formation_workflow, resolve,
};
use tempfile::tempdir;

const DEFINITION: &str =
    "version = 1\nid = 'work'\ncoordinator = 'lead'\nroles = [{ id = 'lead' }]\n";

#[test]
fn existing_definitions_contribute_no_workflow_layer() {
    let path = Path::new("formation.toml");
    assert!(
        parse_formation_workflow(path, DEFINITION)
            .unwrap()
            .is_none()
    );
    assert!(
        parse_formation_workflow(path, &format!("{DEFINITION}[workflow]\n"))
            .unwrap()
            .is_some()
    );
}

#[test]
fn supplies_a_typed_formation_layer_with_source_provenance() {
    let repository = tempdir().unwrap();
    std::fs::write(
        repository.path().join(".azami.toml"),
        "version = 1\n[language]\ncommunication = 'ja'\n[shipping]\nautomatic = true\n[shipping.checks]\nfull_suite = 'repository-suite'\n",
    )
    .unwrap();
    let repo = load_repository_config(repository.path()).unwrap().unwrap();
    let path = repository.path().join("formation.toml");
    let source = format!(
        "{DEFINITION}[workflow.language]\nartifact = 'en'\n[workflow.guidance.roles]\nlead = 'docs/lead.md'\n[workflow.shipping]\nautomatic = false\n[workflow.shipping.checks]\nselector = 'formation-checks'\n"
    );
    let formation = parse_formation_workflow(&path, &source).unwrap().unwrap();
    let resolved = resolve(
        ResolveInputs {
            repository: Some(&repo),
            formation: Some(&formation),
            ..ResolveInputs::default()
        },
        &Environment::default(),
        &Invocation::default(),
    )
    .unwrap();
    let workflow = resolved.workflow;
    let source = Origin::File(FileLayer::Formation, &path);
    assert!(!workflow.automatic.value);
    assert_eq!(workflow.automatic.origin, source);
    assert_eq!(workflow.communication.unwrap().value, "ja");
    assert_eq!(workflow.artifact.unwrap().origin, source);
    assert_eq!(workflow.roles["lead"].value, Path::new("docs/lead.md"));
    assert!(matches!(
        workflow.check_mode.unwrap().value,
        CheckMode::Selector(name) if name == "formation-checks"
    ));
    assert!(workflow.full_suite.is_none());
}

#[test]
fn rejects_disallowed_keys_and_preserves_the_original_location() {
    let path = Path::new("formation.toml");
    for table in [
        "[workflow]\nlang = 'ja'\n",
        "[workflow.formation]\ndefinition = 'other.toml'\n",
        "[workflow.shipping.review]\nrequired_by_change_type = {}\n",
        "[workflow.policy]\nlocked_keys = []\n",
        "[workflow]\ntoken = 'private-example'\n",
        "[workflow.shipping]\nautomatic = 'private-example'\n",
    ] {
        let error = parse_formation_workflow(path, &format!("{DEFINITION}{table}")).unwrap_err();
        assert!(
            matches!(
                &error,
                ConfigError::Invalid { path: found, kind: InvalidConfig::Schema, line, column }
                    if found == path && *line >= 5 && *column >= 1
            ),
            "{error}"
        );
        assert!(!error.to_string().contains("private-example"));
        assert!(!format!("{error:?}").contains("private-example"));
    }

    let error = parse_formation_workflow(
        path,
        &format!("{DEFINITION}[workflow.language]\ncommunicaton = 'ja'\n"),
    )
    .unwrap_err();
    assert!(matches!(
        error,
        ConfigError::Invalid {
            line: 6,
            column: 1,
            ..
        }
    ));
}

#[test]
fn reports_an_unsupported_version_before_validating_workflow_fields() {
    let path = Path::new("formation.toml");
    let source = "# Example\nversion = 2\n[workflow]\nfuture_key = true\n";
    let error = parse_formation_workflow(path, source).unwrap_err();
    assert!(matches!(
        error,
        ConfigError::Invalid {
            kind: InvalidConfig::UnsupportedVersion,
            line: 2,
            column: 11,
            ..
        }
    ));
}
