//! Presentation language selection and rendering with caller-supplied catalogs.

mod catalog;
mod language;

pub use catalog::{Catalog, CatalogError, MessageValue};
pub use language::{
    ConfiguredLanguage, Language, LanguageSource, ResolvedLanguage, resolve_language,
    resolve_language_with_source, resolve_native_language, resolve_native_language_with_source,
};
