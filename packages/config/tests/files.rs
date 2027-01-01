use std::{fs, path::Path};

use azami_config::{
    ConfigError, InvalidConfig, load_repository_config, load_user_config, user_config_path,
};
use tempfile::tempdir;

#[test]
fn discovers_user_settings_with_absolute_xdg_and_home_fallback() {
    let root = tempdir().unwrap();
    let home = root.path().join("home");
    let xdg = root.path().join("settings");
    let relative = Path::new("relative");

    assert_eq!(
        user_config_path(Some(&xdg), None).unwrap(),
        xdg.join("azami/config.toml"),
    );
    for xdg in [None, Some(Path::new("")), Some(relative)] {
        assert_eq!(
            user_config_path(xdg, Some(&home)).unwrap(),
            home.join(".config/azami/config.toml"),
        );
    }
    assert_eq!(user_config_path(Some(relative), None), None);
}

#[test]
fn reads_user_envelope_and_preserves_missing_and_legacy_as_absent() {
    let home = tempdir().unwrap();
    let path = user_config_path(None, Some(home.path())).unwrap();
    assert!(load_user_config(None, Some(home.path())).unwrap().is_none());
    fs::create_dir_all(path.parent().unwrap()).unwrap();

    fs::write(
        &path,
        "listen = '127.0.0.1:7420'\nclient_token_sha256 = 'example'\n",
    )
    .unwrap();
    assert!(load_user_config(None, Some(home.path())).unwrap().is_none());

    fs::write(
        &path,
        "version = 1\nlang = 'ja'\nserver_url = 'https://example.org'\n[server]\nhealth_port = 7421\n",
    )
    .unwrap();
    let loaded = load_user_config(None, Some(home.path())).unwrap().unwrap();
    assert_eq!(loaded.path, path);
    assert_eq!(loaded.settings.lang.as_deref(), Some("ja"));
    assert_eq!(
        loaded.settings.server.unwrap().health_port.unwrap().get(),
        7421
    );
}

#[test]
fn discovers_either_repository_policy_and_refuses_duplicates_before_parsing() {
    let repo = tempdir().unwrap();
    let dotfile = repo.path().join(".azami.toml");
    let config_file = repo.path().join(".config/azami.toml");
    assert!(load_repository_config(repo.path()).unwrap().is_none());

    fs::create_dir(repo.path().join(".config")).unwrap();
    let policy = "version = 1\n[language]\ncommunication = 'ja'\n[shipping.review.required_by_change_type]\ndocs = false\n";
    for path in [&dotfile, &config_file] {
        fs::write(path, policy).unwrap();
        let loaded = load_repository_config(repo.path()).unwrap().unwrap();
        assert_eq!(&loaded.path, path);
        assert_eq!(
            loaded.settings.language.communication.as_deref(),
            Some("ja")
        );
        assert_eq!(
            loaded
                .settings
                .shipping
                .review
                .required_by_change_type
                .get("docs"),
            Some(&false)
        );
        fs::remove_file(path).unwrap();
    }

    fs::write(&dotfile, "malformed").unwrap();
    fs::write(&config_file, policy).unwrap();
    assert!(matches!(
        load_repository_config(repo.path()),
        Err(ConfigError::DuplicateRepositoryFiles { primary, alternate })
            if primary == config_file && alternate == dotfile
    ));
}

#[test]
fn reports_located_schema_errors_without_echoing_input() {
    let repo = tempdir().unwrap();
    let path = repo.path().join(".azami.toml");
    let cases = [
        (
            "# header\n[language]\nartifact = 'en'\n",
            InvalidConfig::MissingVersion,
            1,
            1,
            None,
        ),
        (
            "# header\nversion = 2\nunknown = true\n",
            InvalidConfig::UnsupportedVersion,
            2,
            11,
            Some("version"),
        ),
        (
            "version = 1\n[language]\nartifcat = 'private-example'\n",
            InvalidConfig::Schema,
            3,
            1,
            Some("language.artifcat"),
        ),
        (
            "version = 1\n[language]\nartifact = true\n",
            InvalidConfig::Schema,
            3,
            12,
            Some("language.artifact"),
        ),
        (
            "version = 1\nlang = 'private-example'\n",
            InvalidConfig::Schema,
            2,
            1,
            Some("lang"),
        ),
    ];
    for (source, expected_kind, expected_line, expected_column, expected_setting) in cases {
        fs::write(&path, source).unwrap();
        let error = load_repository_config(repo.path()).unwrap_err();
        assert!(
            matches!(
                &error,
                ConfigError::Invalid { path: found, kind, line, column, setting }
                    if found == &path && *kind == expected_kind && *line == expected_line && *column == expected_column && setting.as_deref() == expected_setting
            ),
            "{error} for {expected_kind:?}"
        );
        assert!(!error.to_string().contains("private-example"));
        assert!(!error.to_string().contains("artifcat"));
    }
}

#[test]
fn rejects_credentials_and_wrong_sources_without_exposing_the_value() {
    let home = tempdir().unwrap();
    let path = user_config_path(Some(home.path()), None).unwrap();
    fs::create_dir(path.parent().unwrap()).unwrap();
    for source in [
        "version = 1\ntoken = 'private-example'\n",
        "version = 1\nserver_url = 'https://alex:private-example@example.org'\n",
        "version = 1\n[shipping.review.required_by_change_type]\ndocs = false\n",
    ] {
        fs::write(&path, source).unwrap();
        let error = load_user_config(Some(home.path()), None).unwrap_err();
        assert!(matches!(error, ConfigError::Invalid { .. }));
        assert!(!error.to_string().contains("private-example"));
        assert!(!format!("{error:?}").contains("private-example"));
    }
}

#[test]
fn an_existing_unreadable_config_is_an_error() {
    let home = tempdir().unwrap();
    let path = user_config_path(Some(home.path()), None).unwrap();
    fs::create_dir_all(&path).unwrap();

    assert!(matches!(
        load_user_config(Some(home.path()), None),
        Err(ConfigError::Read { path: failed, .. }) if failed == path
    ));
}

#[test]
fn empty_user_files_require_a_version() {
    let xdg = tempdir().unwrap();
    let path = user_config_path(Some(xdg.path()), None).unwrap();
    fs::create_dir(path.parent().unwrap()).unwrap();
    fs::write(&path, "# Empty user configuration\n").unwrap();

    assert!(matches!(
        load_user_config(Some(xdg.path()), None),
        Err(ConfigError::Invalid {
            kind: InvalidConfig::MissingVersion,
            line: 1,
            column: 1,
            ..
        })
    ));
}

#[test]
fn check_rules_are_typed_and_exclusive_with_a_selector() {
    let repo = tempdir().unwrap();
    let path = repo.path().join(".azami.toml");
    let rules = "[[shipping.checks.rules]]\npaths = ['docs/**']\nchecks = ['docs']\n";
    fs::write(&path, format!("version = 1\n{rules}")).unwrap();
    let checks = load_repository_config(repo.path())
        .unwrap()
        .unwrap()
        .settings
        .shipping
        .checks
        .unwrap();

    assert!(matches!(
        checks.mode,
        Some(azami_config::CheckMode::Rules(rules))
            if rules[0].paths == ["docs/**"] && rules[0].checks == ["docs"]
    ));

    fs::write(
        &path,
        format!("version = 1\n[shipping.checks]\nselector = 'pick-checks'\n{rules}"),
    )
    .unwrap();
    assert!(matches!(
        load_repository_config(repo.path()),
        Err(ConfigError::Invalid {
            kind: InvalidConfig::Schema,
            ..
        })
    ));
}

#[test]
fn user_check_rules_are_exclusive_with_a_selector() {
    let xdg = tempdir().unwrap();
    let path = xdg.path().join("azami/config.toml");
    fs::create_dir(path.parent().unwrap()).unwrap();
    fs::write(
        &path,
        "version = 1\n[shipping.checks]\nselector = 'pick-checks'\nrules = []\n",
    )
    .unwrap();
    assert!(matches!(
        load_user_config(Some(xdg.path()), None),
        Err(ConfigError::Invalid {
            kind: InvalidConfig::Schema,
            ..
        })
    ));
}

#[test]
fn rejects_duplicate_and_malformed_toml() {
    let repo = tempdir().unwrap();
    let path = repo.path().join(".azami.toml");
    for source in [
        "version = 1\nversion = 1\n",
        "version = 1\n[language\n",
        "version = '1'\n",
    ] {
        fs::write(&path, source).unwrap();
        assert!(matches!(
            load_repository_config(repo.path()),
            Err(ConfigError::Invalid {
                kind: InvalidConfig::Schema,
                ..
            })
        ));
    }
}

#[test]
fn server_sees_only_the_server_table_in_versioned_global_files() {
    use azami_config::{GlobalFileLayer, GlobalServerConfig, parse_global_server_config};

    let path = Path::new("config.toml");
    let decode = |source| parse_global_server_config(path, source, GlobalFileLayer::User);
    let GlobalServerConfig::Versioned(Some(server)) =
        decode("version = 1\nlang = 'ja'\n[server]\nlisten = '[::1]:8120'\nhealth_port = 8121\n")
            .unwrap()
    else {
        panic!("missing versioned server settings");
    };
    assert_eq!(server.listen.unwrap().to_string(), "[::1]:8120");
    assert_eq!(server.health_port.unwrap().get(), 8121);
    assert!(matches!(
        decode("version = 1\nlang = 'ja'\n").unwrap(),
        GlobalServerConfig::Versioned(None)
    ));
    assert!(
        parse_global_server_config(path, "version = 1\nlang = 'ja'\n", GlobalFileLayer::System,)
            .is_err()
    );
}

#[test]
fn legacy_server_files_return_decoded_settings_only_to_the_server() {
    use azami_config::{GlobalFileLayer, GlobalServerConfig, parse_global_server_config};

    let path = Path::new("config.toml");
    let decode = |source| parse_global_server_config(path, source, GlobalFileLayer::User);
    for source in [
        "# Empty legacy server configuration\n",
        "listen = 'localhost:7420'\ndatabase_url = 'sqlite://ledger.db'\nclient_token_sha256 = 'private-example'\n",
    ] {
        assert!(matches!(
            decode(source).unwrap(),
            GlobalServerConfig::Legacy(_)
        ));
    }
    let GlobalServerConfig::Legacy(server) = decode(
        "listen = 'localhost:7420'\ndatabase_url = 'sqlite://fixture-private-ledger.db'\nclient_token_sha256 = 'fixture-private-value'",
    )
    .unwrap()
    else {
        panic!("expected legacy server settings");
    };
    assert_eq!(server.listen.as_deref(), Some("localhost:7420"));
    assert_eq!(
        server.client_token_sha256.as_deref(),
        Some("fixture-private-value")
    );
    assert!(!format!("{server:?}").contains("fixture-private"));
    assert!(matches!(
        decode("lang = 'ja'\n"),
        Err(ConfigError::Invalid {
            kind: InvalidConfig::MissingVersion,
            line: 1,
            column: 1,
            ..
        })
    ));
    let error =
        decode("version = 1\n[server]\nclient_token_sha256 = 'private-example'\n").unwrap_err();
    assert!(!format!("{error:?}").contains("private-example"));
}

#[test]
fn versionless_server_timing_keys_keep_the_missing_version_diagnostic() {
    use azami_config::{GlobalFileLayer, parse_global_server_config};

    let path = Path::new("config.toml");
    let fixture = tempfile::tempdir().unwrap();
    let user_path = fixture.path().join("azami/config.toml");
    std::fs::create_dir_all(user_path.parent().unwrap()).unwrap();

    for timing in [
        "member_credential_ttl_ms = 1000",
        "worker_pairing_link_ttl_ms = 2000",
        "worker_lease_timeout_ms = 12500",
    ] {
        let source = format!("client_token_sha256 = 'fixture-private-value'\n{timing}\n");
        std::fs::write(&user_path, &source).unwrap();
        let client = load_user_config(Some(fixture.path()), None).err().unwrap();
        let system = parse_global_server_config(path, &source, GlobalFileLayer::System)
            .err()
            .unwrap();
        let user = parse_global_server_config(path, &source, GlobalFileLayer::User)
            .err()
            .unwrap();

        for error in [client, system, user] {
            assert!(matches!(
                error,
                ConfigError::Invalid {
                    kind: InvalidConfig::MissingVersion,
                    line: 1,
                    column: 1,
                    ..
                }
            ));
            assert!(
                error
                    .to_string()
                    .ends_with(":1:1: Add the required integer version = 1.")
            );
            assert!(!format!("{error:?} {error}").contains("fixture-private-value"));
        }
    }
}

#[cfg(unix)]
#[test]
fn prepare_worker_adapter_preserves_the_saved_socket_and_unrelated_settings() {
    use azami_config::{load_user_config, prepare_worker_adapter};
    use std::{fs, path::Path};

    let xdg = tempfile::tempdir().unwrap();
    let path = xdg.path().join("azami/config.toml");
    fs::create_dir(path.parent().unwrap()).unwrap();
    fs::write(
        &path,
        "version = 1\nlang = 'ja' # keep this preference\n\n[plugins.herdr.worker]\nenabled  =  true  # approval\nsocket  =  '/example/old.sock'  # endpoint\n",
    )
    .unwrap();
    let endpoint = Path::new("/example/herdr.sock");
    prepare_worker_adapter(&path, "herdr", true, Some(endpoint)).unwrap()().unwrap();
    prepare_worker_adapter(&path, "herdr", false, None).unwrap()().unwrap();
    let disabled = fs::read_to_string(&path).unwrap();
    assert!(disabled.contains("lang = 'ja' # keep this preference"));
    assert!(
        disabled.contains("enabled  =  false  # approval"),
        "{disabled}"
    );
    assert!(
        disabled.contains("socket  =  \"/example/herdr.sock\"  # endpoint"),
        "{disabled}"
    );
    let settings = load_user_config(Some(xdg.path()), None)
        .unwrap()
        .unwrap()
        .settings;
    let worker = settings.plugins["herdr"].worker.as_ref().unwrap();
    assert!(!worker.enabled);
    assert_eq!(worker.socket.as_deref(), Some(endpoint));
    assert!(
        prepare_worker_adapter(&path, "herdr", true, Some(Path::new("relative.sock"))).is_err()
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), disabled);
}
