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
        let values = [("command", MessageValue::Text("azami task list"))];
        for (language, expected) in [
            (
                Language::English,
                "Do not resend. Check azami task list. This Delivery already has a recorded outcome.",
            ),
            (
                Language::Japanese,
                "再送せず、azami task list で確認してください。この配送の結果は記録済みです。",
            ),
        ] {
            let catalog = product_catalog(language).unwrap();
            assert_eq!(
                catalog
                    .render("worker-delivery-outcome-recorded", &values)
                    .unwrap(),
                expected
            );
        }
    }
}
