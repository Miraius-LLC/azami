use std::process::Command;

#[test]
fn executable_and_server_help_are_available() {
    for (args, entries) in [
        (&["--help"][..], &["config", "server", "worker", "mcp"][..]),
        (&["--version"][..], &["azami"][..]),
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
    for (name, english, japanese, adr) in [
        ("worker", "The Node Worker", "Node Worker", "ADR 0007"),
        (
            "mcp",
            "The MCP endpoint over standard input and output",
            "標準入出力",
            "ADR 0002",
        ),
    ] {
        let run = |language, json| {
            let mut command = fixture.azami();
            command.args(["--lang", language]);
            if json {
                command.arg("--json");
            }
            let output = command.arg(name).output().unwrap();
            assert_eq!(output.status.code(), Some(69), "{output:?}");
            assert!(output.stdout.is_empty(), "{output:?}");
            String::from_utf8(output.stderr).unwrap()
        };

        let en = run("en", true);
        assert_eq!(en, run("ja", true));
        assert!(en.starts_with('{'), "{en}");
        assert!(en.contains(english), "{en}");
        assert!(en.contains(adr), "{en}");
        assert!(en.contains(r#""code":"not_implemented""#), "{en}");
        assert!(en.contains(r#""exit_code":69"#), "{en}");
        assert!(en.contains(r#""retry_safe":false"#), "{en}");
        assert!(
            en.contains(&format!(r#""next_commands":["azami {name} --help"]"#)),
            "{en}"
        );
        let terminal = run("en", false);
        assert!(terminal.contains(english), "{terminal}");
        assert!(terminal.contains(adr), "{terminal}");
        let terminal = run("ja", false);
        assert!(terminal.contains(japanese), "{terminal}");
        assert!(terminal.contains(adr), "{terminal}");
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

    for (name, status) in [("worker", 69), ("unknown", 2)] {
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
    for (args, status, code, next) in [
        (
            &["unknown-private-value"][..],
            2,
            "invalid_arguments",
            "azami --help",
        ),
        (
            &["worker"][..],
            69,
            "not_implemented",
            "azami worker --help",
        ),
        (&["mcp"][..], 69, "not_implemented", "azami mcp --help"),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_azami"))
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
        assert_eq!(output.status.code(), Some(69), "{flags:?}: {output:?}");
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
