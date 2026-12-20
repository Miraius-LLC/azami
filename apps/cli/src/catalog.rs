use std::sync::OnceLock;

use azami_i18n::{Catalog, CatalogError, Language};

/// Load the shared product messages embedded in this application.
pub fn product_catalog(language: Language) -> Result<Catalog, CatalogError> {
    let source = match language {
        Language::English => include_str!("../../../locales/en.ftl"),
        Language::Japanese => include_str!("../../../locales/ja.ftl"),
    };
    Catalog::new(language, source)
}

pub(super) fn cached_product_catalog(language: Language) -> Option<&'static Catalog> {
    static ENGLISH: OnceLock<Option<Catalog>> = OnceLock::new();
    static JAPANESE: OnceLock<Option<Catalog>> = OnceLock::new();

    let catalog = match language {
        Language::English => &ENGLISH,
        Language::Japanese => &JAPANESE,
    };
    catalog
        .get_or_init(|| product_catalog(language).ok())
        .as_ref()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_embedded_cli_text_in_each_language() {
        for (language, expected) in [
            (Language::English, "Coordinate coding agents in formations."),
            (
                Language::Japanese,
                "コーディングエージェントのフォーメーションを調整します。",
            ),
        ] {
            let catalog = product_catalog(language).unwrap();
            assert_eq!(catalog.render("cli-about", &[]).unwrap(), expected);
        }
    }

    #[test]
    fn renders_owned_console_prompt_and_draft_controls_in_each_language() {
        for (language, enter, cancel) in [
            (
                Language::English,
                "Enter to type a command",
                "Ctrl+C to cancel prompt",
            ),
            (
                Language::Japanese,
                "Enter でコマンド入力",
                "Ctrl+C で送信待ちを取消",
            ),
        ] {
            let catalog = product_catalog(language).unwrap();
            let waiting = catalog
                .render("cli-owned-console-prompt-waiting", &[])
                .unwrap();
            assert!(waiting.contains(enter));
            assert!(waiting.contains(cancel));
            assert!(
                !catalog
                    .render("cli-owned-console-draft-kept", &[])
                    .unwrap()
                    .is_empty()
            );
        }
    }
}
