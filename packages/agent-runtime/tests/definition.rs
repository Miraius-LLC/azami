use azami_agent_runtime::{
    AgentDefinition, AgentDefinitionError, NativeRoute, bundled_definitions,
};

const MINIMAL: &str = "version = 1\nid = \"test-agent\"\ndisplay_name = \"Test Agent\"\n";

#[test]
fn loads_the_bundled_products() {
    let [claude, codex, agy] = bundled_definitions().unwrap();

    assert_eq!(claude.id.as_str(), "claude-code");
    assert_eq!(claude.display_name, "Claude Code");
    assert_eq!(
        claude.invocation_env.as_deref(),
        Some("CLAUDE_CODE_SESSION_ID")
    );
    assert_eq!(claude.native_routes, [NativeRoute::SessionSocket]);
    assert!(!claude.shared_server_conversations);

    assert_eq!(codex.id.as_str(), "codex");
    assert_eq!(codex.display_name, "Codex");
    assert_eq!(codex.invocation_env.as_deref(), Some("CODEX_THREAD_ID"));
    assert_eq!(codex.session_env.as_deref(), Some("CODEX_SESSION_ID"));
    assert_eq!(codex.native_routes, [NativeRoute::SessionQueue]);
    assert!(!codex.shared_server_conversations);
    assert_eq!(agy.id.as_str(), "agy");
    assert!(agy.shared_server_conversations);
}

#[test]
fn reports_an_unsupported_version_before_validating_its_fields() {
    let error = AgentDefinition::parse("version = 2\nfuture_key = true\n").unwrap_err();

    assert!(matches!(
        error,
        AgentDefinitionError::UnsupportedVersion { version: 2, span }
            if span == (10..11)
    ));
}

#[test]
fn requires_an_integer_version() {
    for source in [
        "id = \"test-agent\"\ndisplay_name = \"Test Agent\"\n",
        "version = \"1\"\nid = \"test-agent\"\ndisplay_name = \"Test Agent\"\n",
    ] {
        assert!(AgentDefinition::parse(source).is_err(), "{source}");
    }
}

#[test]
fn rejects_unknown_keys_in_the_definition() {
    for (extra, key) in [
        ("model = \"example\"\n", "model"),
        ("account = \"example\"\n", "account"),
        ("cli_version = \"1.2.3\"\n", "cli_version"),
        ("[host_aliases]\nother = [\"test\"]\n", "host_aliases"),
    ] {
        let error = AgentDefinition::parse(&format!("{MINIMAL}{extra}")).unwrap_err();
        assert!(error.to_string().contains(key), "{error}");
    }
}

#[test]
fn rejects_unknown_route_values_and_duplicate_toml_keys() {
    for extra in ["native_routes = [\"unknown\"]\n", "id = \"duplicate\"\n"] {
        assert!(AgentDefinition::parse(&format!("{MINIMAL}{extra}")).is_err());
    }
}

#[test]
fn rejects_invalid_runtime_ids_and_blank_names() {
    for id in ["", "Claude_Code", "-test", "test--agent", "test-"] {
        let source = format!("version = 1\nid = \"{id}\"\ndisplay_name = \"Name\"\n");
        let error = AgentDefinition::parse(&source).unwrap_err();
        assert!(matches!(
            error,
            AgentDefinitionError::InvalidRuntimeId { .. }
        ));
    }

    let error =
        AgentDefinition::parse("version = 1\nid = \"test\"\ndisplay_name = \"  \"\n").unwrap_err();
    assert!(matches!(
        error,
        AgentDefinitionError::BlankDisplayName { .. }
    ));
}

#[test]
fn decodes_optional_routes_as_empty_when_omitted() {
    let definition = AgentDefinition::parse(MINIMAL).unwrap();

    assert_eq!(definition.version, 1);
    assert!(definition.native_routes.is_empty());
}
