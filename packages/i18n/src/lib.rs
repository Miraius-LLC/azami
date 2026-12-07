//! Presentation language selection and rendering with caller-supplied catalogs.

mod catalog;
mod language;

pub use catalog::{Catalog, CatalogError, MessageValue};
pub use language::{ConfiguredLanguage, Language, resolve_language, resolve_native_language};
