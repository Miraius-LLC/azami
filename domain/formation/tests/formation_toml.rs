use azami_formation::FormationDefinition;

const VALID: &str = "\
version = 1
id = 'review'
coordinator = 'lead'

[[roles]]
id = 'lead'

[[roles]]
id = 'reviewer'
";

#[test]
fn reads_roles_and_task_defaults() {
    let input = format!(
        "{VALID}\n[task_defaults]\ntouching = ['README.md']\nacceptance = ['Review the draft']\n"
    );
    let definition = FormationDefinition::from_toml(&input).unwrap();
    assert_eq!(definition.id.0, "review");
    assert_eq!(definition.coordinator.0, "lead");
    assert_eq!(definition.roles.len(), 2);
    assert_eq!(definition.roles[0].id.0, "lead");
    assert_eq!(definition.roles[1].id.0, "reviewer");
    assert_eq!(definition.task_defaults.touching, ["README.md"]);
    assert_eq!(definition.task_defaults.acceptance, ["Review the draft"]);
}

#[test]
fn omitted_defaults_are_empty() {
    let definition = FormationDefinition::from_toml(VALID).unwrap();
    assert!(definition.task_defaults.touching.is_empty());
    assert!(definition.task_defaults.acceptance.is_empty());
}

#[test]
fn rejects_an_unknown_key_at_each_level() {
    for (input, line) in [
        (format!("extra = true\n{VALID}"), 1),
        (format!("{VALID}extra = true\n"), 10),
        (format!("{VALID}\n[task_defaults]\nextra = true\n"), 12),
    ] {
        let error = FormationDefinition::from_toml(&input).unwrap_err();
        assert_eq!((error.line, error.column), (line, 1));
        assert!(error.to_string().contains("unknown field `extra`"));
    }
}

#[test]
fn reports_a_missing_role_id_at_its_table() {
    let input = format!("{VALID}\n[[roles]]\n");
    let error = FormationDefinition::from_toml(&input).unwrap_err();
    assert_eq!((error.line, error.column), (11, 1));
    assert!(error.to_string().contains("missing field `id`"));
}

#[test]
fn reports_a_type_mismatch_at_the_value() {
    let input = VALID.replace("id = 'review'", "id = 17");
    let error = FormationDefinition::from_toml(&input).unwrap_err();
    assert_eq!((error.line, error.column), (2, 6));
    assert!(error.to_string().contains("expected a string"));
}

#[test]
fn reports_the_second_role_id_when_it_is_a_duplicate() {
    let input = VALID
        .replace("id = 'reviewer'", "id = 'lead'")
        .replace('\n', "\r\n");
    let error = FormationDefinition::from_toml(&input).unwrap_err();
    assert_eq!((error.line, error.column), (9, 6));
    assert_eq!(
        error.to_string(),
        "line 9, column 6: duplicate Role ID \"lead\""
    );
}

#[test]
fn reports_an_unsupported_version_at_the_version_value() {
    let input = VALID.replace("version = 1", "version = 2");
    let error = FormationDefinition::from_toml(&input).unwrap_err();
    assert_eq!((error.line, error.column), (1, 11));
    assert!(
        error
            .to_string()
            .contains("unsupported Formation version 2")
    );
}

#[test]
fn reports_an_unknown_coordinator_at_its_id() {
    let input = VALID.replace("coordinator = 'lead'", "coordinator = 'missing'");
    let error = FormationDefinition::from_toml(&input).unwrap_err();
    assert_eq!((error.line, error.column), (3, 15));
    assert!(
        error
            .to_string()
            .contains("coordinator Role \"missing\" is not defined")
    );
}

#[test]
fn requires_the_version_field() {
    let input = VALID.strip_prefix("version = 1\n").unwrap();
    let error = FormationDefinition::from_toml(input).unwrap_err();
    assert_eq!((error.line, error.column), (1, 1));
    assert!(error.to_string().contains("missing field `version`"));
}

#[test]
fn reports_a_syntax_error_at_the_unexpected_character() {
    let input = VALID.replace("id = 'review'", "id = @");
    let error = FormationDefinition::from_toml(&input).unwrap_err();
    assert_eq!((error.line, error.column), (2, 6));
    assert!(error.to_string().starts_with("line 2, column 6: "));
}

#[test]
fn unsupported_version_is_reported_before_validating_its_fields() {
    let added_key = VALID.replace("version = 1", "version = 2\nnew_key = true");
    for input in [added_key.as_str(), "version = 2\n"] {
        let error = FormationDefinition::from_toml(input).unwrap_err();
        assert_eq!(
            error.to_string(),
            "line 1, column 11: unsupported Formation version 2; expected 1"
        );
    }
}

#[test]
fn reports_blank_ids_before_an_unknown_coordinator() {
    let input = VALID.replace("coordinator = 'lead'", "coordinator = 'missing'");
    for (id, line, message) in [("review", 2, "Formation"), ("reviewer", 9, "Role")] {
        let input = input.replace(&format!("id = '{id}'"), "id = ' '");
        let error = FormationDefinition::from_toml(&input).unwrap_err();
        assert_eq!((error.line, error.column), (line, 6));
        assert_eq!(
            error.to_string(),
            format!("line {line}, column 6: {message} ID must not be blank"),
        );
    }
}

#[test]
fn rejects_legacy_defaults_with_a_position_and_replacement() {
    let input =
        format!("{VALID}\n[task_defaults]\ntouching = ['src/']\nacceptance = ['Checks pass']\n");
    let definition = FormationDefinition::from_toml(&input).unwrap();
    let encoded = toml::to_string(&definition).unwrap();
    assert!(encoded.contains("[task_defaults]"));
    let decoded: FormationDefinition = toml::from_str(&encoded).unwrap();
    assert_eq!(decoded, definition);
    let legacy = input.replace("task_defaults", "assignment_defaults");
    let error = FormationDefinition::from_toml(&legacy).unwrap_err();
    assert_eq!((error.line, error.column), (11, 2));
    assert!(
        error
            .to_string()
            .contains("Rename assignment_defaults to task_defaults; keep version = 1")
    );
    let both = format!("{input}\n[assignment_defaults]\n");
    assert!(FormationDefinition::from_toml(&both).is_err());
}
