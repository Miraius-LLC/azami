use azami_agent_runtime::{
    AgentCatalog, AgentCatalogError, AgentDefinition, AgentDefinitionError, NativeRoute,
};

const CLAUDE: &str = r#"
version = 1
id = "claude-code"
display_name = "Claude Code"
[host_aliases]
herdr = ["claude"]
"#;

const CODEX: &str = r#"
version = 1
id = "codex"
display_name = "Codex"
[host_aliases]
herdr = ["codex"]
"#;

#[test]
fn keeps_native_routes_in_declared_order() {
    let definition = AgentDefinition::parse(
        r#"
version = 1
id = "test-agent"
display_name = "Test Agent"
native_routes = ["session-queue", "session-socket"]
"#,
    )
    .unwrap();

    assert_eq!(
        definition.native_routes,
        [NativeRoute::SessionQueue, NativeRoute::SessionSocket]
    );
}

#[test]
fn rejects_duplicate_native_routes_at_the_second_value() {
    let source = r#"
version = 1
id = "test-agent"
display_name = "Test Agent"
native_routes = ["session-queue", "session-socket", "session-queue"]
"#;

    let error = AgentDefinition::parse(source).unwrap_err();
    let AgentDefinitionError::DuplicateNativeRoute { span } = error else {
        panic!("unexpected error: {error}");
    };
    assert_eq!(span.start, source.rfind("\"session-queue\"").unwrap());
    assert_eq!(&source[span], "\"session-queue\"");
}

#[test]
fn resolves_bundled_herdr_aliases_by_exact_name() {
    let catalog = AgentCatalog::bundled().unwrap();

    assert_eq!(
        catalog.resolve_herdr_alias("claude").unwrap().id.as_str(),
        "claude-code"
    );
    assert_eq!(
        catalog.resolve_herdr_alias("codex").unwrap().id.as_str(),
        "codex"
    );

    for alias in ["unknown", "claude-code", "Claude", " claude "] {
        assert!(catalog.resolve_herdr_alias(alias).is_none(), "{alias}");
    }
}

#[test]
fn rejects_duplicate_runtime_ids_even_with_different_aliases() {
    let duplicate = CODEX.replace("id = \"codex\"", "id = \"claude-code\"");

    let error = AgentCatalog::parse([CLAUDE, duplicate.as_str()]).unwrap_err();
    assert!(matches!(error, AgentCatalogError::DuplicateId { id } if id == "claude-code"));
}

#[test]
fn rejects_a_herdr_alias_claimed_by_multiple_runtimes() {
    let duplicate = CODEX.replace("herdr = [\"codex\"]", "herdr = [\"claude\"]");

    let error = AgentCatalog::parse([CLAUDE, duplicate.as_str()]).unwrap_err();
    assert!(matches!(error, AgentCatalogError::DuplicateHerdrAlias { alias } if alias == "claude"));
}

#[test]
fn rejects_repeated_and_blank_herdr_aliases_within_one_definition() {
    let duplicate = CLAUDE.replace("[\"claude\"]", "[\"claude\", \"claude\"]");
    let error = AgentCatalog::parse([duplicate.as_str()]).unwrap_err();
    assert!(matches!(error, AgentCatalogError::DuplicateHerdrAlias { alias } if alias == "claude"));

    let blank = CLAUDE.replace("[\"claude\"]", "[\"  \"]");
    let error = AgentCatalog::parse([blank.as_str()]).unwrap_err();
    assert!(matches!(error, AgentCatalogError::BlankHerdrAlias { id } if id == "claude-code"));
}
