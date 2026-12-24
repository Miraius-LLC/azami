use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentError, FluentResource};
use thiserror::Error;

use crate::Language;

/// A scalar supplied as a named Fluent argument.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MessageValue<'a> {
    Text(&'a str),
    Number(f64),
    Boolean(bool),
}

/// A failure to load or render a message catalog.
#[derive(Debug, Error)]
pub enum CatalogError {
    #[error("invalid Fluent language tag")]
    LanguageTag,
    #[error("invalid Fluent syntax: {0:?}")]
    Syntax(Vec<FluentError>),
    #[error("conflicting Fluent entries: {0:?}")]
    Resource(Vec<FluentError>),
    #[error("no message value for {0:?}")]
    MissingMessage(String),
    #[error("could not render message {key:?}: {errors:?}")]
    Format {
        key: String,
        errors: Vec<FluentError>,
    },
}

/// A Fluent resource prepared for repeated rendering in one language.
pub struct Catalog(FluentBundle<FluentResource>);

impl Catalog {
    /// Parse a caller-supplied FTL resource and reject invalid or duplicate entries.
    pub fn new(language: Language, source: &str) -> Result<Self, CatalogError> {
        Self::for_tag(language.tag(), source)
    }

    /// Parse a catalog whose language tag comes from a product catalog registry.
    pub fn for_tag(tag: &str, source: &str) -> Result<Self, CatalogError> {
        let resource = parse_resource(source)?;
        let locale = tag.parse().map_err(|_| CatalogError::LanguageTag)?;
        let mut bundle = FluentBundle::new_concurrent(vec![locale]);
        // Keep interpolated terminal and machine-readable values byte-for-byte.
        bundle.set_use_isolating(false);
        bundle
            .add_resource(resource)
            .map_err(CatalogError::Resource)?;
        Ok(Self(bundle))
    }

    /// Add a caller-owned resource to this language using the same Fluent terms.
    pub fn with_source(mut self, source: &str) -> Result<Self, CatalogError> {
        self.0
            .add_resource(parse_resource(source)?)
            .map_err(CatalogError::Resource)?;
        Ok(self)
    }

    /// Render a message value. Formatting failures return an error instead of partial text.
    pub fn render(
        &self,
        key: &str,
        values: &[(&str, MessageValue<'_>)],
    ) -> Result<String, CatalogError> {
        let pattern = self
            .0
            .get_message(key)
            .and_then(|message| message.value())
            .ok_or_else(|| CatalogError::MissingMessage(key.to_owned()))?;
        let mut args = FluentArgs::new();
        for (name, value) in values {
            match *value {
                MessageValue::Text(text) => args.set(*name, text),
                MessageValue::Number(number) => args.set(*name, number),
                MessageValue::Boolean(flag) => args.set(*name, if flag { "true" } else { "false" }),
            }
        }
        let mut errors = Vec::new();
        let rendered = self.0.format_pattern(pattern, Some(&args), &mut errors);
        if errors.is_empty() {
            Ok(rendered.into_owned())
        } else {
            Err(CatalogError::Format {
                key: key.to_owned(),
                errors,
            })
        }
    }
}

fn parse_resource(source: &str) -> Result<FluentResource, CatalogError> {
    FluentResource::try_new(source.to_owned()).map_err(|(_, errors)| {
        CatalogError::Syntax(errors.into_iter().map(FluentError::from).collect())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const EN: &str = "hello = Hello, { $name }!\ncount = { $total ->\n    [one] One item\n   *[other] Many items\n    }";
    const JA: &str = "hello = { $name }さん、こんにちは！\ncount = { $total ->\n    [1] 一件\n   *[other] 複数件\n    }";

    #[test]
    fn loads_and_renders_catalogs() {
        let en = Catalog::new(Language::English, EN).expect("valid English catalog");
        let ja = Catalog::new(Language::Japanese, JA).expect("valid Japanese catalog");

        assert_eq!(
            en.render("hello", &[("name", MessageValue::Text("Ada"))])
                .unwrap(),
            "Hello, Ada!"
        );
        assert_eq!(
            ja.render("hello", &[("name", MessageValue::Text("Ada"))])
                .unwrap(),
            "Adaさん、こんにちは！"
        );

        for (amount, english, japanese) in
            [(1.0, "One item", "一件"), (3.0, "Many items", "複数件")]
        {
            let args = [("total", MessageValue::Number(amount))];
            assert_eq!(en.render("count", &args).unwrap(), english);
            assert_eq!(ja.render("count", &args).unwrap(), japanese);
        }
    }

    #[test]
    fn rejects_invalid_and_duplicate_entries() {
        assert!(matches!(
            Catalog::new(Language::English, "hello = {"),
            Err(CatalogError::Syntax(_))
        ));
        assert!(matches!(
            Catalog::new(Language::English, "hello = First\nhello = Second\n"),
            Err(CatalogError::Resource(_))
        ));
    }

    #[test]
    fn rejects_missing_messages_and_arguments() {
        let en = Catalog::new(Language::English, EN).expect("valid catalog");
        assert!(matches!(
            en.render("absent", &[]),
            Err(CatalogError::MissingMessage(_))
        ));
        assert!(matches!(
            en.render("hello", &[]),
            Err(CatalogError::Format { .. })
        ));
    }
}
