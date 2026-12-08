//! Resolve display language before parsing or loading operational settings.

use std::{env, ffi::OsStr, path::Path};

use azami_config::{DISPLAY_LANGUAGE_ENV, DisplayPreference, resolve_display_preference};
use azami_i18n::{ConfiguredLanguage, Language, resolve_native_language};

pub(super) fn language(flag: Option<&OsStr>) -> Language {
    let environment = env::var_os(DISPLAY_LANGUAGE_ENV);
    let xdg_config_home = env::var_os("XDG_CONFIG_HOME");
    let home = env::var_os("HOME");
    resolve(
        flag,
        environment.as_deref(),
        xdg_config_home.as_deref().map(Path::new),
        home.as_deref().map(Path::new),
        |preference| resolve_native_language(None, None, preference),
    )
}

fn resolve(
    flag: Option<&OsStr>,
    environment: Option<&OsStr>,
    xdg_config_home: Option<&Path>,
    home: Option<&Path>,
    select_language: impl FnOnce(ConfiguredLanguage<'_>) -> Language,
) -> Language {
    let preference = resolve_display_preference(flag, environment, xdg_config_home, home);
    let configured = match &preference {
        DisplayPreference::Value(value) => ConfiguredLanguage::Value(value),
        DisplayPreference::Unset => ConfiguredLanguage::Unset,
        DisplayPreference::Unavailable => ConfiguredLanguage::Unavailable,
    };
    select_language(configured)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use azami_i18n::resolve_language;

    #[test]
    fn selects_language_with_shared_user_configuration() {
        let xdg = tempfile::tempdir().unwrap();
        let path = xdg.path().join("azami/config.toml");
        let select = |os_locale: &str| {
            resolve(None, None, Some(xdg.path()), None, |preference| {
                resolve_language(None, None, preference, [os_locale])
            })
        };

        assert_eq!(select("ja"), Language::Japanese);

        fs::create_dir(path.parent().unwrap()).unwrap();
        fs::write(&path, "version = 1\nlang = [\n").unwrap();
        assert_eq!(select("ja"), Language::English);

        fs::write(&path, "version = 1\nlang = 'ja'\n").unwrap();
        assert_eq!(select("en"), Language::Japanese);
    }

    #[test]
    fn normalizes_the_environment_preference_before_using_os_locales() {
        for (value, expected) in [
            ("ja_JP.UTF-8", Language::Japanese),
            ("fr-FR", Language::English),
        ] {
            assert_eq!(
                resolve(None, Some(OsStr::new(value)), None, None, |preference| {
                    resolve_language(None, None, preference, ["ja"])
                }),
                expected
            );
        }
    }
}
