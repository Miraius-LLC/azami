use std::process::Command;

#[test]
fn executable_and_server_help_are_available() {
    for (args, entries) in [
        (&["--help"][..], &["config", "server", "worker", "mcp"][..]),
        (&["--version"][..], &["azami"][..]),
        (
            &["worker", "--help"][..],
            &["join", "pairing", "revoke"][..],
        ),
        (
            &["server", "--help"][..],
            &[
                "--listen",
                "--bind-address",
                "--config",
                "--check-ready",
                "migrate",
            ][..],
        ),
        (&["server", "migrate", "--help"][..], &["--config"][..]),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_azami"))
            .args(args)
            .output()
            .expect("azami should start");
        assert!(
            output.status.success(),
            "azami {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let help = String::from_utf8(output.stdout).expect("help should be UTF-8");
        assert!(!help.contains("--database-url"));
        for entry in entries {
            assert!(help.contains(entry), "azami {args:?} should list {entry}");
        }
    }
}

#[test]
fn executable_localizes_root_and_nested_help_using_display_precedence() {
    let fixture = ServerConfigFixture::new("localized-help");
    fixture.write("xdg/azami/config.toml", "version = 1\nlang = 'ja'\n");

    for (args, environment, expected) in [
        (
            &["--lang", "ja", "worker", "--help"][..],
            "en",
            &["Worker のデプロイ設定", "--config"][..],
        ),
        (
            &["--lang", "en", "worker", "--help"][..],
            "ja",
            &["Read Worker deployment settings", "--config"][..],
        ),
        (
            &["--lang", "ja", "--help"][..],
            "en",
            &["使い方:", "フォーメーションを調整", "--lang", "使用例:"][..],
        ),
        (
            &["--lang=ja", "server", "migrate", "--help"][..],
            "en",
            &["使い方:", "未適用の台帳マイグレーション", "--config"][..],
        ),
        (
            &["--lang", "en", "--help"][..],
            "ja",
            &["Usage:", "Coordinate coding agents"][..],
        ),
        (
            &["--lang=", "--help"][..],
            "en",
            &["Usage:", "Coordinate coding agents"][..],
        ),
        (&["--lang", " ", "--help"][..], "ja", &["使い方:"][..]),
        (&["--help"][..], "en", &["Usage:"][..]),
        (&["--help", "--", "--lang=ja"][..], "en", &["Usage:"][..]),
        (
            &["--lang", "ja", "--help", "--", "--lang=en"][..],
            "en",
            &["使い方:"][..],
        ),
        (&["--lang=", "--help"][..], " ", &["使い方:"][..]),
        (&["--help"][..], "", &["使い方:"][..]),
        (&["--lang", "fr", "--help"][..], "ja", &["Usage:"][..]),
        (
            &["--lang", "ja", "help", "server"][..],
            "en",
            &["使い方:", "中央サーバー"][..],
        ),
    ] {
        let output = fixture
            .azami()
            .args(args)
            .env("AZAMI_LANG", environment)
            .env("LANG", "en_US.UTF-8")
            .output()
            .expect("start azami");
        assert!(output.status.success(), "{args:?}: {output:?}");
        assert!(output.stderr.is_empty(), "{args:?}: {output:?}");
        let help = String::from_utf8(output.stdout).expect("help should be UTF-8");
        for entry in expected {
            assert!(help.contains(entry), "{args:?} should list {entry}: {help}");
        }
    }
}

#[test]
fn executable_localizes_config_explain_help() {
    let fixture = ServerConfigFixture::new("config-explain-help");
    for (language, config, explain, json) in [
        (
            "ja",
            "共有設定を確認します。",
            "有効な公開設定とその出どころを表示します。",
            "コマンドの結果と診断を JSON で出力します。",
        ),
        (
            "en",
            "Inspect shared configuration.",
            "Show effective public settings and their sources.",
            "Write command results and diagnostics as JSON.",
        ),
    ] {
        for (args, expected) in [
            (&["--help"][..], &[config][..]),
            (&["config", "--help"][..], &[explain][..]),
            (
                &["config", "explain", "--help"][..],
                &[explain, "--json", json][..],
            ),
        ] {
            let output = fixture
                .azami()
                .args(["--lang", language])
                .args(args)
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            assert!(output.stderr.is_empty(), "{output:?}");
            let help = String::from_utf8(output.stdout).unwrap();
            for entry in expected {
                assert!(help.contains(entry), "{language} {args:?}: {help}");
            }
        }
    }
}

#[test]
fn executable_rejects_missing_repeated_and_misplaced_language_flags() {
    let fixture = ServerConfigFixture::new("invalid-language-flag");
    for (args, expected) in [
        (&["--lang"][..], "Invalid command-line arguments."),
        (&["--lang", "--help"][..], "Invalid command-line arguments."),
        (
            &["--lang", "ja", "--lang=en", "--help"][..],
            "コマンドライン引数が無効です。",
        ),
        (
            &["server", "--lang=ja", "--help"][..],
            "Invalid command-line arguments.",
        ),
        (
            &["--help", "--lang", "ja"][..],
            "Invalid command-line arguments.",
        ),
        (
            &["--version", "--lang=ja"][..],
            "Invalid command-line arguments.",
        ),
    ] {
        let output = fixture
            .azami()
            .args(args)
            .env("AZAMI_LANG", "en")
            .output()
            .expect("start azami");
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty(), "{args:?}: {output:?}");
        assert_failure(&output.stderr, "invalid_arguments", false, "azami --help");
        let stderr = String::from_utf8(output.stderr).expect("diagnostic should be UTF-8");
        assert!(stderr.contains(expected), "{args:?}: {stderr}");
    }
}

#[test]
fn json_diagnostics_remain_english_across_display_languages() {
    let fixture = ServerConfigFixture::new("json-diagnostics");
    for (name, status, code, english, japanese, next) in [
        (
            "worker",
            12,
            "client_authentication_failed",
            "The server rejected the Client or Worker credential.",
            "サーバーが Client または Worker の資格情報を拒否しました。",
            "azami worker join --help",
        ),
        (
            "mcp",
            69,
            "not_implemented",
            "The MCP endpoint over standard input and output",
            "標準入出力",
            "azami mcp --help",
        ),
    ] {
        let run = |language, json| {
            let mut command = fixture.azami();
            command.args(["--lang", language]);
            if json {
                command.arg("--json");
            }
            let output = command.arg(name).output().unwrap();
            assert_eq!(output.status.code(), Some(status), "{output:?}");
            assert!(output.stdout.is_empty(), "{output:?}");
            String::from_utf8(output.stderr).unwrap()
        };

        let en = run("en", true);
        assert_eq!(en, run("ja", true));
        assert!(en.starts_with('{'), "{en}");
        assert!(en.contains(english), "{en}");
        assert!(en.contains(&format!(r#""code":"{code}""#)), "{en}");
        assert!(en.contains(&format!(r#""exit_code":{status}"#)), "{en}");
        assert!(en.contains(r#""retry_safe":false"#), "{en}");
        assert!(
            en.contains(&format!(r#""next_commands":["{next}"]"#)),
            "{en}"
        );
        let terminal = run("en", false);
        assert!(terminal.contains(english), "{terminal}");
        let terminal = run("ja", false);
        assert!(terminal.contains(japanese), "{terminal}");
    }
}

#[test]
fn duplicate_language_flag_preserves_json_diagnostics() {
    let fixture = ServerConfigFixture::new("duplicate-language-json");
    let invalid = |args: &[&str]| {
        let output = fixture.azami().args(args).output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty(), "{args:?}: {output:?}");
        String::from_utf8(output.stderr).unwrap()
    };
    let first = invalid(&["--lang", "ja", "--json", "worker", "--lang=en"]);
    let last = invalid(&["--lang", "ja", "worker", "--lang=en", "--json"]);
    assert_eq!(first, last);
    assert!(first.starts_with('{'), "{first}");
    assert!(first.contains(r#""code":"invalid_arguments""#), "{first}");
    assert!(first.contains("Invalid command-line arguments."), "{first}");

    let terminated = invalid(&["--lang", "en", "worker", "--", "--json"]);
    assert!(
        terminated.starts_with("invalid_arguments: "),
        "{terminated}"
    );
}

#[test]
fn json_before_and_after_the_subcommand_returns_the_same_diagnostic() {
    let fixture = ServerConfigFixture::new("json-position");
    let run = |args: &[&str], status| {
        let output = fixture
            .azami()
            .args(["--lang", "ja"])
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(status), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty(), "{args:?}: {output:?}");
        let diagnostic = String::from_utf8(output.stderr).unwrap();
        assert!(diagnostic.starts_with('{'), "{args:?}: {diagnostic}");
        diagnostic
    };

    for (name, status) in [("worker", 12), ("unknown", 2)] {
        assert_eq!(
            run(&["--json", name], status),
            run(&[name, "--json"], status)
        );
    }
}

#[test]
fn invalid_display_file_preserves_help_version_and_operational_failures() {
    let fixture = ServerConfigFixture::new("invalid-display-preference");
    fixture.write("xdg/azami/config.toml", "version = 1\nlang = [\n");

    for (args, expected) in [
        (&["--help"][..], "Usage:"),
        (
            &["--version"][..],
            concat!("azami ", env!("CARGO_PKG_VERSION")),
        ),
        (&["server", "--help"][..], "Usage:"),
    ] {
        let output = fixture
            .azami()
            .args(args)
            .env("LANG", "ja_JP.UTF-8")
            .output()
            .expect("start azami");
        assert!(output.status.success(), "{args:?}: {output:?}");
        assert!(output.stderr.is_empty(), "{args:?}: {output:?}");
        assert!(String::from_utf8_lossy(&output.stdout).contains(expected));
    }

    let output = fixture
        .azami()
        .args(["server", "migrate"])
        .output()
        .expect("start azami");
    assert_eq!(output.status.code(), Some(1));
    assert_failure(
        &output.stderr,
        "server_failed",
        false,
        "azami server --help",
    );
}

#[test]
fn rejects_api_and_health_port_conflict_before_binding() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    let output = Command::new(env!("CARGO_BIN_EXE_azami"))
        .args(["server", "--listen", "127.0.0.1:7420"])
        .env("PORT", &port)
        .env("AZAMI_HEALTH_PORT", &port)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("\"code\":\"port_conflict\""), "{stdout}");
    assert!(!stdout.contains("Server listening"), "{stdout}");
    assert_failure(
        &output.stderr,
        "server_failed",
        false,
        "azami server --help",
    );
}

#[test]
fn executable_reports_argument_and_unavailable_command_failures() {
    let fixture = ServerConfigFixture::new("process-exit-codes");
    for (args, status, code, next) in [
        (
            &["unknown-private-value"][..],
            2,
            "invalid_arguments",
            "azami --help",
        ),
        (
            &["worker"][..],
            12,
            "client_authentication_failed",
            "azami worker join --help",
        ),
        (&["mcp"][..], 69, "not_implemented", "azami mcp --help"),
    ] {
        let output = fixture
            .azami()
            .args(args)
            .output()
            .expect("azami should start");
        assert_eq!(output.status.code(), Some(status), "{:?}", output.stderr);
        assert!(output.stdout.is_empty(), "azami {args:?} wrote to stdout");
        assert_failure(&output.stderr, code, false, next);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn failure_exit_status_survives_an_unwritable_stderr() {
    let fixture = ServerConfigFixture::new("unwritable-stderr");
    for flags in [&[][..], &["--json"][..]] {
        let sink = std::fs::OpenOptions::new()
            .write(true)
            .open("/dev/full")
            .expect("open the Linux out-of-space device");
        let output = fixture
            .azami()
            .args(flags)
            .arg("worker")
            .stderr(sink)
            .output()
            .expect("start azami");
        assert_eq!(output.status.code(), Some(12), "{flags:?}: {output:?}");
        assert!(output.stdout.is_empty(), "{flags:?}: {output:?}");
    }
}

#[test]
fn readiness_probe_failure_is_retry_safe() {
    // Hold an open socket without serving HTTP, so the probe reliably times out.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_azami"))
        .args(["server", "--check-ready"])
        .env_remove("PORT")
        .env(
            "AZAMI_HEALTH_PORT",
            listener.local_addr().unwrap().port().to_string(),
        )
        .output()
        .expect("azami should start");
    assert_eq!(output.status.code(), Some(4));
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(
        stdout.contains("\"code\":\"readiness_check_failed\""),
        "{stdout}"
    );
    assert_failure(
        &output.stderr,
        "readiness_check_failed",
        true,
        "azami server --help",
    );
}

#[test]
fn readiness_with_invalid_port_is_a_configuration_failure() {
    let output = Command::new(env!("CARGO_BIN_EXE_azami"))
        .args(["server", "--check-ready"])
        .env("PORT", "0")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains(r#""code":"invalid_port""#), "{stdout}");
    assert_failure(
        &output.stderr,
        "server_failed",
        false,
        "azami server --help",
    );
}

#[test]
fn reference_container_rejects_sqlite_on_startup_and_migration() {
    // Occupy the health port so startup exits even if it stops rejecting SQLite.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let health_port = listener.local_addr().unwrap().port().to_string();
    let azami = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_azami"));
        command
            .env_remove("PORT")
            .env("AZAMI_HEALTH_PORT", &health_port)
            .env("AZAMI_DATABASE_URL", "sqlite://:memory:");
        command
    };

    for args in [
        &["server", "--bind-address", "127.0.0.1"][..],
        &["server", "migrate"][..],
    ] {
        let output = azami()
            .args(args)
            .env("AZAMI_REQUIRE_POSTGRES", "1")
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert!(
            stdout.contains("Configure a PostgreSQL database URL"),
            "{stdout}"
        );
    }

    let output = azami()
        .args(["server", "migrate"])
        .env_remove("AZAMI_REQUIRE_POSTGRES")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
}

#[test]
fn json_success_is_reported_after_server_logs() {
    let fixture = ServerConfigFixture::new("json-migration");
    let output = fixture
        .azami()
        .args(["--lang", "ja", "--json", "server", "migrate"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(
        stdout.contains("Ledger migrations are complete"),
        "{stdout}"
    );
    assert_eq!(stdout.lines().last(), Some(r#"{"result":null}"#));
}

#[cfg(target_os = "linux")]
#[test]
fn json_success_write_failure_reports_an_english_diagnostic() {
    let fixture = ServerConfigFixture::new("unwritable-stdout");
    let sink = std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .expect("open the Linux out-of-space device");
    let output = fixture
        .azami()
        .args(["--lang", "ja", "--json", "server", "migrate"])
        .stdout(sink)
        .output()
        .expect("start azami");
    assert_eq!(output.status.code(), Some(74), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(
        stderr,
        concat!(
            r#"{"code":"output_failed","message":"The result could not be written. "#,
            r#"Check the output destination and inspect the command's effects before retrying.","#,
            r#""retry_safe":false,"next_commands":["azami --help"],"exit_code":74}"#,
            "\n",
        ),
    );
}

#[test]
fn migration_and_readiness_cannot_be_requested_together() {
    let output = Command::new(env!("CARGO_BIN_EXE_azami"))
        .args(["--lang", "en", "server", "--check-ready", "migrate"])
        .env("PORT", "0")
        .output()
        .expect("azami should start");
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert_failure(
        &output.stderr,
        "invalid_arguments",
        false,
        "azami server migrate --help",
    );
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.contains("--check-ready cannot be used with migrate"),
        "{stderr}"
    );
}

#[test]
fn server_migration_loads_only_explicit_deployment_files() {
    let fixture = ServerConfigFixture::new("explicit");
    for relative in [".azami/config.toml", ".azami.toml"] {
        fixture.write(relative, "private-value = [");
    }
    fixture.write("deployment.toml", "listen = '127.0.0.1:8120'\n");

    let output = fixture
        .azami()
        .args(["server", "migrate"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");

    let output = fixture
        .azami()
        .args(["server", "migrate"])
        .env("AZAMI_CONFIG", ".azami/config.toml")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(!String::from_utf8_lossy(&output.stdout).contains("private-value"));
    assert_failure(
        &output.stderr,
        "server_failed",
        false,
        "azami server --help",
    );

    let output = fixture
        .azami()
        .args(["server", "migrate", "--config", "deployment.toml"])
        .env("AZAMI_CONFIG", ".azami/config.toml")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");

    let output = fixture
        .azami()
        .args(["server", "migrate", "--config", "missing.toml"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_failure(
        &output.stderr,
        "server_failed",
        false,
        "azami server --help",
    );
}

#[test]
fn versioned_and_legacy_user_files_preserve_the_health_port() {
    let fixture = ServerConfigFixture::new("health-port");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    for file in [
        format!("version = 1\nlang = 'ja'\n[server]\nhealth_port = {port}\n"),
        format!("health_port = {port}\n"),
    ] {
        fixture.write("xdg/azami/config.toml", &file);
        let output = fixture
            .azami()
            .args(["server", "--listen", "127.0.0.1:7420"])
            .env("PORT", port.to_string())
            // If port validation regresses, missing TLS files still prevent a bind.
            .env("AZAMI_TLS_CERT", fixture.0.join("missing-cert.pem"))
            .env("AZAMI_TLS_KEY", fixture.0.join("missing-key.pem"))
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert!(stdout.contains(r#""code":"port_conflict""#), "{stdout}");
        assert_failure(
            &output.stderr,
            "server_failed",
            false,
            "azami server --help",
        );
    }
}

#[test]
fn config_explain_reports_environment_and_repository_sources() {
    let fixture = ServerConfigFixture::new("explain");
    fixture.write(".git/HEAD", "ref: refs/heads/main\n");
    fixture.write(
        ".config/azami.toml",
        "version = 1\n[language]\nartifact = 'en'\n",
    );
    fixture.write("xdg/azami/config.toml", "version = 1\nlang = 'en'\n");
    std::fs::create_dir_all(fixture.0.join("nested")).unwrap();

    let run = |json| {
        let mut command = fixture.azami();
        command
            .current_dir(fixture.0.join("nested"))
            .args(["config", "explain"])
            .env("AZAMI_LANG", "ja_JP.UTF-8");
        if json {
            command.arg("--json");
        }
        let output = command.output().unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };

    let human = run(false);
    assert!(
        human.contains(r#"lang = "ja" (environment AZAMI_LANG)"#),
        "{human}"
    );
    assert!(human.contains("language.artifact"), "{human}");
    assert!(human.contains(".config/azami.toml"), "{human}");
    let json = run(true);
    assert!(json.starts_with(r#"{"result":{"settings":{"#), "{json}");
    assert_eq!(json.lines().count(), 1, "{json}");
    assert!(
        json.contains(
            r#""lang":{"value":"ja","source":{"kind":"environment","identifier":"AZAMI_LANG"}}"#
        ),
        "{json}"
    );
    assert!(
        json.contains(r#""kind":"repository","identifier":"language.artifact""#),
        "{json}"
    );
    let output = fixture
        .azami()
        .args(["--lang", "ja", "config", "explain", "--json"])
        .env("AZAMI_LANG", "en")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let json = String::from_utf8(output.stdout).unwrap();
    assert!(
        json.contains(r#""lang":{"value":"ja","source":{"kind":"option","identifier":"--lang"}}"#),
        "{json}"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn config_explain_distinguishes_os_locale_and_english_fallback() {
    let fixture = ServerConfigFixture::new("explain-language-fallback");
    for (locale, input, value, source) in [
        ("en_US.UTF-8", None, "en", "os_locale"),
        ("ja_JP.UTF-8", None, "ja", "os_locale"),
        ("C", None, "en", "english_fallback"),
        ("ja_JP.UTF-8", Some("fr-FR"), "en", "english_fallback"),
    ] {
        let mut command = fixture.azami();
        command
            .args(["config", "explain", "--json"])
            .env("LANG", locale);
        if let Some(input) = input {
            command.env("AZAMI_LANG", input);
        }
        let output = command.output().unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
        let json = String::from_utf8(output.stdout).unwrap();
        assert!(
            json.contains(&format!(
                r#""lang":{{"value":"{value}","source":{{"kind":"default","identifier":"{source}"}}}}"#
            )),
            "{json}"
        );
    }
}

#[test]
fn config_explain_reports_safe_failures_before_writing_stdout() {
    let fixture = ServerConfigFixture::new("explain-invalid");
    fixture.write(
        "xdg/azami/config.toml",
        "version = 1\nserver_url = 'https://private-value@example.test'\n",
    );

    let run = |args: &[&str]| {
        let output = fixture
            .azami()
            .args(["config", "explain"])
            .args(args)
            .output()
            .unwrap();
        assert!(output.stdout.is_empty(), "{output:?}");
        assert!(!String::from_utf8_lossy(&output.stderr).contains("private-value"));
        output
    };

    let human = run(&[]);
    assert_eq!(human.status.code(), Some(78));
    assert_failure(
        &human.stderr,
        "invalid_configuration",
        false,
        "azami config explain",
    );
    assert!(String::from_utf8_lossy(&human.stderr).contains("config.toml:2:"));

    let json = run(&["--json"]);
    assert_eq!(json.status.code(), Some(78));
    let diagnostic = String::from_utf8(json.stderr).unwrap();
    for expected in [
        r#""code":"invalid_configuration""#,
        "config.toml:2:",
        r#""retry_safe":false"#,
        r#""next_commands":["azami config explain"]"#,
        r#""exit_code":78"#,
    ] {
        assert!(diagnostic.contains(expected), "{diagnostic}");
    }

    let invalid = run(&["--json", "--unknown"]);
    assert_eq!(invalid.status.code(), Some(2));
    let diagnostic = String::from_utf8(invalid.stderr).unwrap();
    assert!(
        diagnostic.starts_with(r#"{"code":"invalid_arguments""#),
        "{diagnostic}"
    );
    assert!(diagnostic.contains(r#""exit_code":2"#), "{diagnostic}");
}

#[test]
fn worker_resolves_provider_socket_before_contacting_the_server() {
    let fixture = ServerConfigFixture::new("worker-provider-socket");
    fixture.write("worker.toml", "[worker]\nprovider_socket = ''\n");

    let run = |socket_override: Option<&str>| {
        let mut worker = fixture.azami();
        worker.args(["--json", "worker", "--config", "worker.toml"]);
        if let Some(path) = socket_override {
            worker.env("AZAMI_WORKER_PROVIDER_SOCKET", path);
        }
        worker.output().unwrap()
    };

    let invalid = run(None);
    assert_eq!(invalid.status.code(), Some(78), "{invalid:?}");
    assert!(invalid.stdout.is_empty(), "{invalid:?}");
    let diagnostic = String::from_utf8(invalid.stderr).unwrap();
    assert!(
        diagnostic.contains(r#""code":"invalid_configuration""#),
        "{diagnostic}"
    );

    let valid = run(Some("provider.sock"));
    assert_eq!(valid.status.code(), Some(12), "{valid:?}");
    assert!(valid.stdout.is_empty(), "{valid:?}");
    let diagnostic = String::from_utf8(valid.stderr).unwrap();
    assert!(
        diagnostic.contains(r#""code":"client_authentication_failed""#),
        "{diagnostic}"
    );
}

struct ServerConfigFixture(std::path::PathBuf);

impl ServerConfigFixture {
    fn new(name: &str) -> Self {
        let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("server-config-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        Self(root)
    }

    fn write(&self, relative: &str, source: &str) {
        let path = self.0.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, source).unwrap();
    }

    fn azami(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_azami"));
        command
            .env_clear()
            .current_dir(&self.0)
            .env("XDG_CONFIG_HOME", self.0.join("xdg"))
            .env("XDG_DATA_HOME", self.0.join("data"))
            .env("AZAMI_DATABASE_URL", "sqlite://:memory:");
        command
    }
}

fn assert_failure(stderr: &[u8], code: &str, retry_safe: bool, next: &str) {
    let stderr = std::str::from_utf8(stderr).unwrap();
    assert!(stderr.starts_with(&format!("{code}: ")), "{stderr}");
    assert!(
        stderr.contains(&format!("retry_safe: {retry_safe}")),
        "{stderr}"
    );
    assert!(stderr.ends_with(&format!("next: {next}\n")), "{stderr}");
    assert!(!stderr.contains("private-value"), "{stderr}");
}

#[test]
fn worker_commands_reject_invalid_origins_before_connecting() {
    let fixture = ServerConfigFixture::new("worker-origin-spelling");
    fixture.write("worker.toml", "[worker]\n");
    for args in [
        &[
            "worker",
            "--config",
            "worker.toml",
            "join",
            "http://127.0.0.1:1/path",
        ][..],
        &["worker", "pairing", "http://127.1:4000"][..],
        &["worker", "revoke", "http://127.1:4000", "abcd"][..],
    ] {
        let output = fixture.azami().args(args).output().unwrap();
        assert_eq!(output.status.code(), Some(10), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).starts_with("client_endpoint_rejected: "),
            "{output:?}"
        );
    }
}

#[tokio::test]
async fn client_entries_send_the_resolved_origin_and_unary_budget() {
    use std::{io::Write as _, process::Stdio, time::Duration};

    use tokio::{
        io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader},
        net::TcpListener,
        time::timeout,
    };

    for (worker, budget_ms) in [(false, 4_000), (true, 7_000)] {
        let fixture = ServerConfigFixture::new(if worker {
            "worker-client-settings"
        } else {
            "operator-client-settings"
        });
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let origin = format!("http://{address}");
        let file_origin = if worker {
            "http://127.0.0.1:1"
        } else {
            &origin
        };
        fixture.write(
            "xdg/azami/config.toml",
            &format!(
                "version = 1\nserver_url = '{file_origin}'\n[client]\nunary_deadline_ms = {budget_ms}\n"
            ),
        );
        fixture.write("worker.toml", "[worker]\n");
        let mut command = fixture.azami();
        if worker {
            // The explicit origin must win even if the environment input is invalid.
            command.args(["worker", "--config", "worker.toml", "join", &origin]);
            command.env("AZAMI_SERVER_URL", "invalid-origin");
        } else {
            command.args(["run", "end", "--run", "fixture-run"]);
            command.env(azami_config::CLIENT_TOKEN_ENV, "fixture-client");
        }
        let child = tokio::task::spawn_blocking(move || {
            let mut child = command
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            if worker {
                writeln!(child.stdin.take().unwrap(), "fixture-pairing").unwrap();
            }
            child.wait_with_output().unwrap()
        });

        timeout(Duration::from_secs(5), async {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut lines = BufReader::new(&mut stream).lines();
            let request = lines.next_line().await.unwrap().unwrap();
            assert_eq!(
                request,
                "POST /azami.v1.HandshakeService/Handshake HTTP/1.1"
            );
            let mut host_matches = false;
            let mut budget = None;
            while let Some(line) = lines.next_line().await.unwrap() {
                if line.is_empty() {
                    break;
                }
                let (name, value) = line.split_once(':').unwrap();
                if name.eq_ignore_ascii_case("host") {
                    host_matches = value.trim() == address.to_string();
                }
                if name.eq_ignore_ascii_case("connect-timeout-ms") {
                    budget = Some(value.trim().parse::<u64>().unwrap());
                }
            }
            assert!(host_matches);
            let budget = budget.expect("an explicit unary timeout must reach the server");
            assert!(
                (budget_ms / 2..=budget_ms).contains(&budget),
                "expected the configured {budget_ms} ms budget, received {budget} ms"
            );
            stream
                .write_all(
                    b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await
                .unwrap();
        })
        .await
        .expect("the client should contact the configured endpoint");

        let output = child.await.unwrap();
        assert!(
            !output.status.success(),
            "expected the fixture's authentication rejection"
        );
    }
}

mod worker_connection {

    use std::{net::TcpListener as PortReservation, path::PathBuf, time::Duration};

    use azami_client::{Client, ClientError, Credential, WorkerHandshake, WorkerResources};
    use azami_core::Hooks;
    use azami_server::Config;
    use secrecy::SecretString;
    use tokio::{task::JoinHandle, time::timeout};

    const OPERATOR: &str = "local-operator";
    const LEGACY_WORKER: &str = "legacy-worker";

    struct ServerFixture {
        directory: super::ServerConfigFixture,
        config: PathBuf,
        origin: String,
        listen: String,
    }

    impl ServerFixture {
        fn new(name: &str) -> Self {
            let root = super::ServerConfigFixture::new(name);
            let api = PortReservation::bind("127.0.0.1:0").unwrap();
            let health = PortReservation::bind("127.0.0.1:0").unwrap();
            let listen = api.local_addr().unwrap().to_string();
            let health_port = health.local_addr().unwrap().port();
            let config = root.0.join("server.toml");
            let sqlite = root.0.join("test.db");
            std::fs::write(
            &config,
            format!(
                "listen = '{listen}'\nhealth_port = {health_port}\ndatabase_url = 'sqlite://{}?mode=rwc'\nclient_token_sha256 = '{}'\nworker_token_sha256 = '{}'\nworker_lease_timeout_ms = 20000\n",
                sqlite.display(),
                "e89ea0f9ebb9513d9e60a9155fcd81ba6704ff8a473b65257f36a28b6785f472",
                "b600507d535ff776997e063a1dc17b00d723dd8e963bf466d96f5e96dc22972f",
            ),
        )
        .unwrap();
            Self {
                directory: root,
                config,
                origin: format!("http://{listen}"),
                listen,
            }
        }

        fn worker_client(&self) -> Client {
            let origin =
                azami_config::load_worker_origin(&self.directory.0.join("xdg/azami/worker-origin"))
                    .unwrap();
            assert_eq!(origin, self.origin);
            let store = azami_config::CredentialStore::new(
                Some(self.directory.0.join("data/azami/credentials")),
                azami_config::OsKeyring,
            );
            let target =
                azami_config::CredentialTarget::new(&origin, azami_config::CredentialScope::Worker)
                    .unwrap();
            let credential = store.resolve(&target, None, None, false).unwrap().unwrap();
            Client::new(&origin, 1_000, Credential::Worker(credential.secret)).unwrap()
        }

        async fn start(&self) -> JoinHandle<std::io::Result<()>> {
            let config = Config::load(Some(&self.config), Some(self.listen.clone()), None).unwrap();
            let server =
                tokio::spawn(async move { azami_server::serve(config, &Hooks::default()).await });
            let probe = Client::new(
                &self.origin,
                500,
                Credential::Client(SecretString::from(OPERATOR)),
            )
            .unwrap();
            timeout(Duration::from_secs(5), async {
                // The server binds the socket before its ledger reader is ready.
                while let Err(error) = probe.connect().await {
                    assert!(
                        matches!(
                            error,
                            ClientError::Unavailable | ClientError::DeadlineExceeded
                        ),
                        "unexpected readiness failure: {error}"
                    );
                    assert!(!server.is_finished(), "server exited before becoming ready");
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .expect("server readiness");
            server
        }
    }

    fn report() -> WorkerHandshake {
        WorkerHandshake {
            heartbeat_interval_ms: 200,
            resources: WorkerResources {
                logical_cpus: Some(2),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        }
    }

    async fn run_worker_once(
        client: &Client,
        timing: azami_config::WorkerTiming,
    ) -> (String, String) {
        let (stopping, shutdown) = tokio::sync::oneshot::channel();
        let (connected, mut connections) = tokio::sync::mpsc::unbounded_channel();
        let foreground = azami_worker::run_connection(
            client,
            timing,
            async {
                let _ = shutdown.await;
            },
            move |worker| {
                connected
                    .send((worker.node_id().to_owned(), worker.generation().to_owned()))
                    .unwrap();
            },
            async |_| unreachable!("the fixture has no pending offers"),
        );
        let stop = async {
            let connection = timeout(Duration::from_secs(2), connections.recv())
                .await
                .expect("Worker subscription did not open")
                .unwrap();
            stopping.send(()).unwrap();
            connection
        };
        let (stopped, connection) = tokio::join!(foreground, stop);
        stopped.unwrap();
        connection
    }

    #[tokio::test]
    async fn worker_observations_are_accepted_and_resynchronized_over_the_connection() {
        use azami_client::{
            ObservationContinuityLost, ObservationContinuityReason, ObservationSnapshot,
            ObservedPane, WorkerObservationOutcome, WorkerObservationReport,
        };

        let fixture = ServerFixture::new("worker-observations");
        let server = fixture.start().await;
        let operator = Client::new(
            &fixture.origin,
            1_000,
            Credential::Client(SecretString::from(OPERATOR)),
        )
        .unwrap();
        let grant = operator.grant_worker_pairing().await.unwrap();
        let enrollment = Client::enroll_worker(&fixture.origin, 1_000, grant.pairing_input)
            .await
            .unwrap();
        let client = Client::new(
            &fixture.origin,
            1_000,
            Credential::Worker(enrollment.credential),
        )
        .unwrap();
        let snapshot = |label: &str| {
            WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                panes: vec![ObservedPane {
                    pane_id: "pane".into(),
                    label: Some(label.to_owned()),
                    ..Default::default()
                }],
                ..Default::default()
            }))
        };

        let legacy = client.connect_worker(report()).await.unwrap();
        assert!(!legacy.supports_observations());
        assert_eq!(
            legacy.report_observations(1, snapshot("legacy")).await,
            Err(ClientError::ProtocolIncompatible),
        );
        let observing = client.connect_observing_worker(report()).await.unwrap();
        assert!(observing.supports_observations());
        let _delivery_stream = observing.subscribe_deliveries().await.unwrap();
        assert_eq!(
            observing.report_observations(1, snapshot("initial")).await,
            Ok(WorkerObservationOutcome::Accepted),
        );
        let loss = WorkerObservationReport::ContinuityLost(Box::new(ObservationContinuityLost {
            reason: ObservationContinuityReason::Disconnected.into(),
            ..Default::default()
        }));
        assert_eq!(
            observing.report_observations(2, loss).await,
            Ok(WorkerObservationOutcome::SnapshotRequired),
        );
        assert_eq!(
            observing.report_observations(3, snapshot("fresh")).await,
            Ok(WorkerObservationOutcome::Accepted),
        );
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn observing_worker_resubscribes_after_losing_herdr() {
        use tokio::{
            io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader},
            net::{UnixListener, UnixStream},
        };

        async fn reply(socket: &mut UnixStream, method: &str, response: &str) {
            let mut line = String::new();
            BufReader::new(&mut *socket)
                .read_line(&mut line)
                .await
                .unwrap();
            assert!(line.contains(method), "{line}");
            socket.write_all(response.as_bytes()).await.unwrap();
            socket.write_all(b"\n").await.unwrap();
        }

        async fn subscribe(listener: &UnixListener) -> UnixStream {
            let (mut subscription, _) = listener.accept().await.unwrap();
            reply(
                &mut subscription,
                "events.subscribe",
                r#"{"id":"observations","result":{"type":"subscription_started"}}"#,
            )
            .await;
            let (mut snapshot, _) = listener.accept().await.unwrap();
            reply(
                &mut snapshot,
                "session.snapshot",
                r#"{"id":"snapshot","result":{"type":"session_snapshot","snapshot":{"panes":[{"pane_id":"pane"}]}}}"#,
            )
            .await;
            subscription
        }

        let fixture = ServerFixture::new("worker-herdr");
        let server = fixture.start().await;
        let operator = Client::new(
            &fixture.origin,
            1_000,
            Credential::Client(SecretString::from(OPERATOR)),
        )
        .unwrap();
        let grant = operator.grant_worker_pairing().await.unwrap();
        let enrollment = Client::enroll_worker(&fixture.origin, 1_000, grant.pairing_input)
            .await
            .unwrap();
        let target = azami_config::CredentialTarget::new(
            &fixture.origin,
            azami_config::CredentialScope::Worker,
        )
        .unwrap();
        azami_config::CredentialStore::new(
            Some(fixture.directory.0.join("data/azami/credentials")),
            azami_config::OsKeyring,
        )
        .save_enrollment(&target, Ok(enrollment.credential))
        .unwrap();
        azami_config::save_worker_origin(
            &fixture.directory.0.join("xdg/azami/worker-origin"),
            &fixture.origin,
        )
        .unwrap();
        let client = fixture.worker_client();
        // The build directory can exceed the Unix socket path limit.
        struct SocketPath(PathBuf);

        impl Drop for SocketPath {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }

        let socket = std::env::temp_dir().join(format!(
            "azami-herdr-{}-{}.sock",
            std::process::id(),
            fixture.listen.rsplit(':').next().unwrap(),
        ));
        let listener = UnixListener::bind(&socket).unwrap();
        let provider = azami_plugin_herdr::HerdrWorkerProvider::default();
        let _socket = SocketPath(socket);
        let settings = azami_config::resolve_worker(
            azami_config::ResolveInputs::default(),
            &azami_config::Environment::capture(|_| None),
            &azami_config::Invocation::default(),
            None,
            Some(&_socket.0),
        )
        .unwrap();

        timeout(Duration::from_secs(5), async {
            let (host, subscription) = tokio::join!(
                azami_worker::start_host(Some(&provider), &settings),
                subscribe(&listener)
            );
            let (connected, ready) = tokio::sync::oneshot::channel();
            let (stop, shutdown) = tokio::sync::oneshot::channel();
            let mut connected = Some(connected);
            let running = azami_worker::run_connection_with_host(
                &client,
                azami_config::WorkerDeployment::default().resolve().unwrap(),
                host.unwrap(),
                async { shutdown.await.unwrap() },
                |worker| {
                    assert!(worker.supports_observations());
                    connected.take().expect("same connection").send(()).unwrap();
                },
                async |_| unreachable!("the fixture has no pending offers"),
            );
            let simulate_loss = async {
                ready.await.unwrap();
                drop(subscription);
                // A new Herdr subscription means the server answered the Worker
                // loss report on the current generation.
                let _refreshed = subscribe(&listener).await;
                stop.send(()).unwrap();
            };
            let (result, ()) = tokio::join!(running, simulate_loss);
            result.unwrap();
        })
        .await
        .expect("Worker resubscribes without reconnecting to the server");

        // Launch the binary with both socket variables set to different values.
        // The configured path must win over provider-side discovery.
        struct WorkerProcess(std::process::Child);

        impl Drop for WorkerProcess {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }

        let _worker = WorkerProcess(
            fixture
                .directory
                .azami()
                .arg("worker")
                .env("AZAMI_WORKER_PROVIDER_SOCKET", &_socket.0)
                .env(
                    "HERDR_SOCKET_PATH",
                    fixture.directory.0.join("discovery.sock"),
                )
                .spawn()
                .unwrap(),
        );
        let _subscription = timeout(Duration::from_secs(5), subscribe(&listener))
            .await
            .expect("CLI passed the resolved socket to the Worker provider");

        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
    }

    #[tokio::test]
    async fn worker_enrollment_is_operator_only_single_use_and_survives_server_restart() {
        let fixture = ServerFixture::new("worker-connection");
        let first_server = fixture.start().await;
        let operator = Client::new(
            &fixture.origin,
            1_000,
            Credential::Client(SecretString::from(OPERATOR)),
        )
        .unwrap();
        assert_eq!(operator.connect().await, Ok(1));
        let unprivileged = Client::new(
            &fixture.origin,
            1_000,
            Credential::Worker(SecretString::from(LEGACY_WORKER)),
        )
        .unwrap();
        assert_eq!(
            unprivileged.grant_worker_pairing().await.err(),
            Some(ClientError::AuthenticationFailed)
        );
        let revoked = operator.grant_worker_pairing().await.unwrap();
        operator.revoke_worker(&revoked.node_id).await.unwrap();
        assert_eq!(
            Client::enroll_worker(&fixture.origin, 1_000, revoked.pairing_input)
                .await
                .err(),
            Some(ClientError::WorkerPairingRevoked)
        );
        let link = operator.grant_worker_pairing().await.unwrap();
        fixture.directory.write(
            "invalid-worker.toml",
            "[worker]\nreconnect_initial_delay_ms = 2000\nreconnect_max_delay_ms = 100\n",
        );
        let invalid = fixture
            .directory
            .azami()
            .args([
                "worker",
                "--config",
                "invalid-worker.toml",
                "join",
                &fixture.origin,
            ])
            .output()
            .unwrap();
        assert_eq!(invalid.status.code(), Some(78), "{invalid:?}");
        fixture.directory.write(
            "long-heartbeat.toml",
            "[worker]\nheartbeat_interval_ms = 20000\n",
        );
        let mut join = fixture.directory.azami();
        join.args([
            "worker",
            "--config",
            "long-heartbeat.toml",
            "join",
            &fixture.origin,
        ]);
        let input = link.pairing_input.clone();
        let joined = tokio::task::spawn_blocking(move || {
            use secrecy::ExposeSecret as _;
            use std::{io::Write as _, process::Stdio};
            let mut command = join
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            writeln!(command.stdin.take().unwrap(), "{}", input.expose_secret()).unwrap();
            command.wait_with_output().unwrap()
        })
        .await
        .unwrap();
        assert!(joined.status.success(), "{joined:?}");
        assert!(joined.stdout.is_empty(), "{joined:?}");
        assert!(joined.stderr.is_empty(), "{joined:?}");
        let mut start = fixture.directory.azami();
        start.args(["worker", "--config", "long-heartbeat.toml"]);
        let rejected = tokio::task::spawn_blocking(move || start.output().unwrap())
            .await
            .unwrap();
        assert_eq!(rejected.status.code(), Some(78), "{rejected:?}");
        super::assert_failure(
            &rejected.stderr,
            "invalid_configuration",
            false,
            "azami worker --help",
        );
        assert_eq!(
            Client::enroll_worker(&fixture.origin, 1_000, link.pairing_input)
                .await
                .err(),
            Some(ClientError::WorkerPairingInvalid)
        );

        let client = fixture.worker_client();
        let first = client.connect_worker(report()).await.unwrap();
        let mut first_stream = first.subscribe_deliveries().await.unwrap();
        first.heartbeat().await.unwrap();
        assert_eq!(first.node_id(), link.node_id);
        let replacement = client.connect_worker(report()).await.unwrap();
        assert_eq!(replacement.node_id(), first.node_id());
        assert_ne!(first.generation(), replacement.generation());
        replacement.heartbeat().await.unwrap();
        assert_eq!(first.heartbeat().await, Err(ClientError::Unavailable));
        assert!(
            timeout(Duration::from_secs(1), first_stream.receive())
                .await
                .unwrap()
                .unwrap()
                .is_none()
        );

        first_server.abort();
        assert!(first_server.await.unwrap_err().is_cancelled());
        let second_server = fixture.start().await;
        let reconnected = fixture
            .worker_client()
            .connect_worker(report())
            .await
            .unwrap();
        assert_eq!(reconnected.node_id(), link.node_id);
        assert_ne!(reconnected.generation(), replacement.generation());
        assert_eq!(
            unprivileged.revoke_worker(&link.node_id).await,
            Err(ClientError::AuthenticationFailed)
        );
        let reconnected_stream = reconnected.subscribe_deliveries().await.unwrap();
        drop(reconnected_stream);
        timeout(Duration::from_secs(2), async {
            loop {
                match reconnected.heartbeat().await {
                    Ok(()) => tokio::task::yield_now().await,
                    Err(ClientError::Unavailable) => break,
                    Err(error) => panic!("unexpected disconnect outcome: {error}"),
                }
            }
        })
        .await
        .expect("dropping the stream did not retire the generation");

        let timing = azami_config::WorkerDeployment {
            heartbeat_interval_ms: std::num::NonZeroU64::new(100),
            ..Default::default()
        }
        .resolve()
        .unwrap();
        let (first_node, first_generation) =
            run_worker_once(&fixture.worker_client(), timing).await;
        assert_eq!(first_node, link.node_id);
        assert_ne!(first_generation, reconnected.generation());

        let (second_node, second_generation) =
            run_worker_once(&fixture.worker_client(), timing).await;
        assert_eq!(second_node, first_node);
        assert_ne!(first_generation, second_generation);

        let current = client.connect_worker(report()).await.unwrap();
        let mut reconnected_stream = current.subscribe_deliveries().await.unwrap();
        operator.revoke_worker(&link.node_id).await.unwrap();
        operator.revoke_worker(&link.node_id).await.unwrap();
        assert!(
            timeout(Duration::from_secs(1), reconnected_stream.receive())
                .await
                .unwrap()
                .unwrap()
                .is_none()
        );
        assert_eq!(
            client.connect_worker(report()).await.err(),
            Some(ClientError::AuthenticationFailed)
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let directory = fixture.directory.0.join("data/azami/credentials");
            let file = std::fs::read_dir(directory)
                .unwrap()
                .next()
                .unwrap()
                .unwrap()
                .path();
            std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o644)).unwrap();
            let unsafe_store = fixture.directory.azami().arg("worker").output().unwrap();
            assert_eq!(unsafe_store.status.code(), Some(78), "{unsafe_store:?}");
            super::assert_failure(
                &unsafe_store.stderr,
                "invalid_configuration",
                false,
                "azami worker join --help",
            );
            assert!(
                String::from_utf8(unsafe_store.stderr)
                    .unwrap()
                    .contains("owner-only")
            );
        }
        second_server.abort();
    }
    #[tokio::test]
    #[ignore = "opt-in loopback Worker connection latency experiment"]
    async fn worker_connect_latency() {
        let fixture = ServerFixture::new("worker-connect-latency");
        let server = fixture.start().await;
        let operator = Client::new(
            &fixture.origin,
            1_000,
            Credential::Client(SecretString::from(OPERATOR)),
        )
        .unwrap();
        let link = operator.grant_worker_pairing().await.unwrap();
        let enrolled = Client::enroll_worker(&fixture.origin, 1_000, link.pairing_input)
            .await
            .unwrap();
        let client = Client::new(
            &fixture.origin,
            1_000,
            Credential::Worker(enrolled.credential),
        )
        .unwrap();
        let mut samples = Vec::new();
        for index in 0..33 {
            let started = std::time::Instant::now();
            let worker = client.connect_worker(report()).await.unwrap();
            let subscription = worker.subscribe_deliveries().await.unwrap();
            let elapsed = started.elapsed().as_micros();
            assert_eq!(worker.node_id(), enrolled.node_id);
            drop(subscription);
            if index >= 3 {
                samples.push(elapsed);
            }
        }
        samples.sort_unstable();
        eprintln!(
            "worker_connect samples={} min_us={} p50_us={} p95_us={} max_us={}",
            samples.len(),
            samples[0],
            samples[14],
            samples[28],
            samples[29]
        );
        server.abort();
    }
}

#[test]
fn config_explain_uses_defaults_without_creating_configuration_files() {
    let fixture = ServerConfigFixture::new("explain-defaults");
    fixture.write(".git/HEAD", "ref: refs/heads/main\n");

    let output = fixture
        .azami()
        .env("HOME", fixture.0.join("home"))
        .env_remove("AZAMI_DATABASE_URL")
        .args(["config", "explain"])
        .output()
        .expect("start azami without configuration");

    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    let settings = String::from_utf8(output.stdout).unwrap();
    for expected in [
        "client.unary_deadline_ms = 10000 (default)",
        "delivery.deadline_ms = 30000 (default)",
    ] {
        assert!(settings.lines().any(|line| line == expected), "{settings}");
    }
    for relative in [
        "xdg/azami/config.toml",
        "home/.config/azami/config.toml",
        ".config/azami.toml",
        ".azami.toml",
    ] {
        assert!(!fixture.0.join(relative).exists(), "created {relative}");
    }
}
