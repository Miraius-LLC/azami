//! Presentation language selection and rendering with caller-supplied catalogs.

mod catalog;
mod catalog_check;
mod language;

pub use catalog::{Catalog, CatalogError, MessageValue};
pub use catalog_check::{CatalogCheckError, check_catalogs};
pub use language::{
    ConfiguredLanguage, Language, LanguageSource, ResolvedLanguage, resolve_language,
    resolve_language_with_source, resolve_native_language, resolve_native_language_with_source,
};
