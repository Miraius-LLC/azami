use std::process::Command;

#[test]
fn executable_and_server_help_are_available() {
    for (args, entries) in [
        (&["--help"][..], &["server", "worker", "mcp"][..]),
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
fn executable_rejects_missing_repeated_and_misplaced_language_flags() {
    let fixture = ServerConfigFixture::new("invalid-language-flag");
    for args in [
        &["--lang"][..],
        &["--lang", "--help"][..],
        &["--lang", "ja", "--lang=en", "--help"][..],
        &["server", "--lang=ja", "--help"][..],
        &["--help", "--lang", "ja"][..],
        &["--version", "--lang=ja"][..],
    ] {
        let output = fixture.azami().args(args).output().expect("start azami");
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty(), "{args:?}: {output:?}");
        assert_failure(&output.stderr, "invalid_arguments", false, "azami --help");
        let stderr = String::from_utf8(output.stderr).expect("diagnostic should be UTF-8");
        assert!(
            stderr.contains("Invalid command-line arguments."),
            "{stderr}"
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
fn migration_and_readiness_cannot_be_requested_together() {
    let output = Command::new(env!("CARGO_BIN_EXE_azami"))
        .args(["server", "--check-ready", "migrate"])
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
