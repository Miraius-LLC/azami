#![cfg(target_os = "linux")]

use std::process::Command;

use azami_i18n::{ConfiguredLanguage, resolve_native_language};

#[test]
fn linux_environment_locale_order() {
    const EXPECTED: &str = "AZAMI_I18N_TEST_LOCALE";
    if let Ok(expected) = std::env::var(EXPECTED) {
        assert_eq!(
            resolve_native_language(None, None, ConfiguredLanguage::Unset).tag(),
            expected
        );
        return;
    }

    // Isolate environment changes in a child test process.
    let executable = std::env::current_exe().expect("test executable");
    for (values, expected) in [
        (["fr:ja_JP.UTF-8", "en", "en", "en"], "ja"),
        (["", "en", "ja", "ja"], "en"),
        (["", "", "ja", "en"], "ja"),
        (["", "", "", "ja"], "ja"),
        (["fr", "C.UTF-8", "POSIX", ""], "en"),
    ] {
        let output = Command::new(&executable)
            .args(["--exact", "linux_environment_locale_order"])
            .envs(
                ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"]
                    .into_iter()
                    .zip(values),
            )
            .env(EXPECTED, expected)
            .output()
            .expect("run native locale test");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains("1 passed;"),
            "locale values {values:?}: {stdout}"
        );
    }
}
