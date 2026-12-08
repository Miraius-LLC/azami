#[path = "../../locales/check.rs"]
mod catalog;

fn main() -> Result<(), azami_i18n::CatalogCheckError> {
    catalog::check()
}
