/// A language supported by the presentation catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    #[default]
    English,
    Japanese,
}

impl Language {
    /// The primary language subtag used in the catalog.
    pub const fn tag(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Japanese => "ja",
        }
    }

    /// Normalize a locale or language tag and return a supported language.
    pub fn from_locale(locale: &str) -> Option<Self> {
        let primary = locale.trim().split(['-', '_', '.', '@']).next()?;
        if primary.eq_ignore_ascii_case("en") {
            Some(Self::English)
        } else if primary.eq_ignore_ascii_case("ja") {
            Some(Self::Japanese)
        } else {
            None
        }
    }
}

/// The user display preference supplied by the configuration boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfiguredLanguage<'a> {
    Value(&'a str),
    Unset,
    Unavailable,
}

/// The source that selected the effective presentation language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LanguageSource {
    /// A supported command-line, environment, or configured preference.
    Explicit,
    /// The first supported locale in the supplied OS preferences.
    OsLocale,
    /// English was selected because the winning input could not supply a language.
    EnglishFallback,
}

/// A presentation language and the source that selected it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedLanguage {
    pub language: Language,
    pub source: LanguageSource,
}

impl ResolvedLanguage {
    fn from_supported(language: Option<Language>, source: LanguageSource) -> Self {
        language.map_or(
            Self {
                language: Language::English,
                source: LanguageSource::EnglishFallback,
            },
            |language| Self { language, source },
        )
    }
}

/// Resolve presentation from command-line, environment, configuration, then ordered locales.
///
/// An unsupported explicit value or an unavailable configuration selects English.
/// Blank values allow the search to continue. Ordered locales skip unsupported values.
pub fn resolve_language(
    flag: Option<&str>,
    env: Option<&str>,
    configured: ConfiguredLanguage<'_>,
    locales: impl IntoIterator<Item = impl AsRef<str>>,
) -> Language {
    resolve_language_with_source(flag, env, configured, locales).language
}

/// Resolve presentation with the same input order as [`resolve_language`].
///
/// A supported English preference keeps its original source. Unsupported explicit
/// preferences, unavailable configuration, and exhausted OS locales use the fallback source.
pub fn resolve_language_with_source(
    flag: Option<&str>,
    env: Option<&str>,
    configured: ConfiguredLanguage<'_>,
    locales: impl IntoIterator<Item = impl AsRef<str>>,
) -> ResolvedLanguage {
    if let Some(value) = [flag, env]
        .into_iter()
        .flatten()
        .find(|value| !value.trim().is_empty())
    {
        return ResolvedLanguage::from_supported(
            Language::from_locale(value),
            LanguageSource::Explicit,
        );
    }

    match configured {
        ConfiguredLanguage::Value(value) if !value.trim().is_empty() => {
            return ResolvedLanguage::from_supported(
                Language::from_locale(value),
                LanguageSource::Explicit,
            );
        }
        ConfiguredLanguage::Unavailable => {
            return ResolvedLanguage {
                language: Language::English,
                source: LanguageSource::EnglishFallback,
            };
        }
        ConfiguredLanguage::Value(_) | ConfiguredLanguage::Unset => {}
    }

    ResolvedLanguage::from_supported(
        locales
            .into_iter()
            .find_map(|locale| Language::from_locale(locale.as_ref())),
        LanguageSource::OsLocale,
    )
}

/// Resolve the native presentation language using the operating system's preferred locales.
///
/// The caller supplies the parsed flag, environment preference, and user setting.
pub fn resolve_native_language(
    flag: Option<&str>,
    env: Option<&str>,
    configured: ConfiguredLanguage<'_>,
) -> Language {
    resolve_native_language_with_source(flag, env, configured).language
}

/// Resolve native presentation and report how the effective language was selected.
pub fn resolve_native_language_with_source(
    flag: Option<&str>,
    env: Option<&str>,
    configured: ConfiguredLanguage<'_>,
) -> ResolvedLanguage {
    resolve_language_with_source(
        flag,
        env,
        configured,
        std::iter::once_with(sys_locale::get_locales).flatten(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_explicit_sources_in_order() {
        use ConfiguredLanguage::{Unset, Value};
        use Language::{English, Japanese};

        assert_eq!(
            resolve_language(Some("en"), Some("ja"), Value("ja"), ["ja"]),
            English
        );
        assert_eq!(
            resolve_language(None, Some("en"), Value("ja"), ["ja"]),
            English
        );
        assert_eq!(resolve_language(None, None, Value("ja"), ["en"]), Japanese);
        assert_eq!(
            resolve_language(Some(" "), Some(" "), Value(" "), ["ja"]),
            Japanese
        );
        assert_eq!(resolve_language(None, None, Unset, ["en", "ja"]), English);
    }

    #[test]
    fn handles_unsupported_and_unavailable_explicit_preferences() {
        use ConfiguredLanguage::{Unavailable, Value};
        use Language::{English, Japanese};

        for unsupported in ["fr-FR", "C.UTF-8", "POSIX"] {
            assert_eq!(
                resolve_language(Some(unsupported), Some("ja"), Value("ja"), ["ja"]),
                English
            );
        }
        assert_eq!(resolve_language(None, None, Unavailable, ["ja"]), English);
        assert_eq!(
            resolve_language(None, Some("ja"), Unavailable, ["en"]),
            Japanese
        );
    }

    #[test]
    fn reports_the_source_of_english_and_japanese() {
        use ConfiguredLanguage::{Unavailable, Unset, Value};
        use Language::{English, Japanese};
        use LanguageSource::{EnglishFallback, Explicit, OsLocale};

        for (flag, env, configured, locales, language, source) in [
            (
                Some("en"),
                Some("ja"),
                Value("ja"),
                ["ja", "en"],
                English,
                Explicit,
            ),
            (
                None,
                Some("ja"),
                Unavailable,
                ["en", "ja"],
                Japanese,
                Explicit,
            ),
            (
                Some(" "),
                None,
                Value("ja-JP"),
                ["en", "ja"],
                Japanese,
                Explicit,
            ),
            (None, None, Unset, ["fr", "ja"], Japanese, OsLocale),
            (None, None, Value(" "), ["C", "en"], English, OsLocale),
            (
                Some("fr"),
                None,
                Value("ja"),
                ["ja", "en"],
                English,
                EnglishFallback,
            ),
            (
                None,
                None,
                Unavailable,
                ["ja", "en"],
                English,
                EnglishFallback,
            ),
            (None, None, Unset, ["C", "POSIX"], English, EnglishFallback),
        ] {
            assert_eq!(
                resolve_language_with_source(flag, env, configured, locales),
                ResolvedLanguage { language, source }
            );
        }
        assert_eq!(
            resolve_native_language_with_source(Some("en"), None, Unset),
            ResolvedLanguage {
                language: English,
                source: Explicit
            }
        );
    }

    #[test]
    fn normalizes_supported_tags_and_preserves_preference_order() {
        for value in ["ja", "ja_JP.UTF-8", "ja-JP", " JA_jp@modifier "] {
            assert_eq!(Language::from_locale(value), Some(Language::Japanese));
        }
        assert_eq!(
            resolve_language(
                None,
                None,
                ConfiguredLanguage::Unset,
                ["fr-CA", "C", "ja-JP", "en"]
            ),
            Language::Japanese
        );
        assert_eq!(
            resolve_language(None, None, ConfiguredLanguage::Unset, ["fr", "POSIX"]),
            Language::English
        );
    }
}
