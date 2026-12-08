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
    use azami_i18n::MessageValue;

    use super::*;

    #[test]
    fn renders_embedded_guidance_in_each_language() {
        let values = [("role", MessageValue::Text("reviewer"))];
        for (language, expected) in [
            (
                Language::English,
                "Follow the instructions for your reviewer role.",
            ),
            (
                Language::Japanese,
                "reviewer ロールの指示に従ってください。",
            ),
        ] {
            let catalog = product_catalog(language).unwrap();
            assert_eq!(
                catalog.render("worker-member-guidance", &values).unwrap(),
                expected
            );
        }
    }
}
