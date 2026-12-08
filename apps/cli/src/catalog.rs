use azami_i18n::{Catalog, CatalogError, Language};

/// Load the shared product messages embedded in this application.
pub fn product_catalog(language: Language) -> Result<Catalog, CatalogError> {
    let source = match language {
        Language::English => include_str!("../../../locales/en.ftl"),
        Language::Japanese => include_str!("../../../locales/ja.ftl"),
    };
    Catalog::new(language, source)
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
}
