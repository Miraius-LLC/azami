use azami_agent_runtime::{
    AgentCatalog, AgentCatalogError, AgentDefinition, AgentDefinitionError, NativeRoute,
};

const CLAUDE: &str = r#"
version = 1
id = "claude-code"
display_name = "Claude Code"
"#;

const CODEX: &str = r#"
version = 1
id = "codex"
display_name = "Codex"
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
fn resolves_bundled_runtimes_by_exact_id() {
    let catalog = AgentCatalog::bundled().unwrap();

    assert_eq!(
        catalog.resolve("claude-code").unwrap().id.as_str(),
        "claude-code"
    );
    assert_eq!(catalog.resolve("codex").unwrap().id.as_str(), "codex");

    for id in ["unknown", "claude", "Claude", " claude-code "] {
        assert!(catalog.resolve(id).is_none(), "{id}");
    }
}

#[test]
fn antigravity_is_known_without_a_qualified_delivery_route() {
    let catalog = AgentCatalog::bundled().unwrap();
    let agy = catalog
        .resolve("agy")
        .expect("bundled Antigravity definition");
    assert_eq!(agy.display_name, "Antigravity CLI");
    assert!(agy.invocation_env.is_none());
    assert!(agy.native_routes.is_empty());
}

#[test]
fn rejects_duplicate_runtime_ids() {
    let duplicate = CODEX.replace("id = \"codex\"", "id = \"claude-code\"");

    let error = AgentCatalog::parse([CLAUDE, duplicate.as_str()]).unwrap_err();
    assert!(matches!(error, AgentCatalogError::DuplicateId { id } if id == "claude-code"));
}
