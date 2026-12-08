use std::collections::{BTreeMap, BTreeSet};

use fluent_bundle::{FluentError, FluentResource};
use fluent_syntax::ast::{
    CallArguments, Entry, Expression, InlineExpression, Pattern, PatternElement,
};
use thiserror::Error;

use crate::{CatalogError, Language};

/// A violation of a shared catalog's message contract.
#[derive(Debug, Error)]
pub enum CatalogCheckError {
    #[error("invalid {locale} resource: {source}")]
    Invalid {
        locale: &'static str,
        source: CatalogError,
    },
    #[error("duplicate entry {key:?} in the {locale} resource")]
    Duplicate { locale: &'static str, key: String },
    #[error("missing translation for {key:?} in the {locale} resource")]
    MissingTranslation { locale: &'static str, key: String },
    #[error("message {key:?} has different values, attributes, or variables across languages")]
    TranslationMismatch { key: String },
    #[error("required message {key:?} is missing a value or has unexpected variables")]
    RequiredMessageMismatch { key: String },
}

type Variables<'a> = BTreeSet<&'a str>;

#[derive(PartialEq, Eq)]
struct MessageShape<'a> {
    value: Option<Variables<'a>>,
    attributes: BTreeMap<&'a str, Variables<'a>>,
}

/// Check that both catalog sources agree on their message and variable contracts.
///
/// Each required entry names a message value and its expected variable names.
/// Attribute values, select expressions, and all selector arms are checked.
pub fn check_catalogs(
    english: &str,
    japanese: &str,
    required: &[(&str, &[&str])],
) -> Result<(), CatalogCheckError> {
    let english = parse(Language::English, english)?;
    let japanese = parse(Language::Japanese, japanese)?;
    let english = shape(Language::English, &english)?;
    let japanese = shape(Language::Japanese, &japanese)?;

    for (key, expected) in &english {
        let translation =
            japanese
                .get(key)
                .ok_or_else(|| CatalogCheckError::MissingTranslation {
                    locale: Language::Japanese.tag(),
                    key: key.clone(),
                })?;
        if expected != translation {
            return Err(CatalogCheckError::TranslationMismatch { key: key.clone() });
        }
    }
    if let Some(key) = japanese.keys().find(|key| !english.contains_key(*key)) {
        return Err(CatalogCheckError::MissingTranslation {
            locale: Language::English.tag(),
            key: key.clone(),
        });
    }
    for &(key, variables) in required {
        let expected = variables.iter().copied().collect::<BTreeSet<_>>();
        if english.get(key).and_then(|message| message.value.as_ref()) != Some(&expected) {
            return Err(CatalogCheckError::RequiredMessageMismatch { key: key.into() });
        }
    }
    Ok(())
}

fn parse(language: Language, source: &str) -> Result<FluentResource, CatalogCheckError> {
    FluentResource::try_new(source.to_owned()).map_err(|(_, errors)| CatalogCheckError::Invalid {
        locale: language.tag(),
        source: CatalogError::Syntax(errors.into_iter().map(FluentError::from).collect()),
    })
}

fn shape(
    language: Language,
    resource: &FluentResource,
) -> Result<BTreeMap<String, MessageShape<'_>>, CatalogCheckError> {
    let mut messages = BTreeMap::new();
    for entry in resource.entries() {
        let (key, value, attributes) = match entry {
            Entry::Message(message) => (
                message.id.name.to_owned(),
                message.value.as_ref(),
                &message.attributes,
            ),
            Entry::Term(term) => (
                format!("-{}", term.id.name),
                Some(&term.value),
                &term.attributes,
            ),
            _ => continue,
        };
        let mut attribute_shapes = BTreeMap::new();
        for attribute in attributes {
            if attribute_shapes
                .insert(attribute.id.name, variables(&attribute.value))
                .is_some()
            {
                return Err(CatalogCheckError::Duplicate {
                    locale: language.tag(),
                    key: format!("{key}.{}", attribute.id.name),
                });
            }
        }
        let entry = MessageShape {
            value: value.map(variables),
            attributes: attribute_shapes,
        };
        if messages.insert(key.clone(), entry).is_some() {
            return Err(CatalogCheckError::Duplicate {
                locale: language.tag(),
                key,
            });
        }
    }
    Ok(messages)
}

fn variables<'a>(pattern: &Pattern<&'a str>) -> Variables<'a> {
    let mut names = BTreeSet::new();
    collect_pattern(pattern, &mut names);
    names
}

fn collect_pattern<'a>(pattern: &Pattern<&'a str>, names: &mut Variables<'a>) {
    for element in &pattern.elements {
        if let PatternElement::Placeable { expression } = element {
            collect_expression(expression, names);
        }
    }
}

fn collect_expression<'a>(expression: &Expression<&'a str>, names: &mut Variables<'a>) {
    match expression {
        Expression::Inline(value) => collect_inline(value, names),
        Expression::Select { selector, variants } => {
            collect_inline(selector, names);
            for variant in variants {
                collect_pattern(&variant.value, names);
            }
        }
    }
}

fn collect_inline<'a>(value: &InlineExpression<&'a str>, names: &mut Variables<'a>) {
    match value {
        InlineExpression::VariableReference { id } => {
            names.insert(id.name);
        }
        InlineExpression::Placeable { expression } => collect_expression(expression, names),
        InlineExpression::FunctionReference { arguments, .. }
        | InlineExpression::TermReference {
            arguments: Some(arguments),
            ..
        } => {
            collect_arguments(arguments, names);
        }
        _ => {}
    }
}

fn collect_arguments<'a>(arguments: &CallArguments<&'a str>, names: &mut Variables<'a>) {
    for value in arguments
        .positional
        .iter()
        .chain(arguments.named.iter().map(|arg| &arg.value))
    {
        collect_inline(value, names);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EN: &str = "pick = { $count ->\n    [one] { $item }\n   *[other] Items\n    }";
    const JA: &str = "pick = { $count ->\n    [1] { $item }\n   *[other] 複数件\n    }";

    #[test]
    fn checks_selector_arms_and_required_variable_names() {
        assert!(check_catalogs(EN, JA, &[("pick", &["count", "item"])]).is_ok());
        assert!(matches!(
            check_catalogs(EN, &JA.replace("$item", "$label"), &[]),
            Err(CatalogCheckError::TranslationMismatch { .. })
        ));
        assert!(matches!(
            check_catalogs(EN, JA, &[("pick", &["count"])]),
            Err(CatalogCheckError::RequiredMessageMismatch { .. })
        ));
    }

    #[test]
    fn requires_a_value_for_each_declared_key() {
        assert!(matches!(
            check_catalogs(EN, JA, &[("absent", &[])]),
            Err(CatalogCheckError::RequiredMessageMismatch { .. })
        ));
        let only_attribute = "item =\n    .title = Title";
        assert!(matches!(
            check_catalogs(only_attribute, only_attribute, &[("item", &[])]),
            Err(CatalogCheckError::RequiredMessageMismatch { .. })
        ));
    }

    #[test]
    fn rejects_missing_translations_duplicate_keys_and_invalid_syntax() {
        for (en, ja) in [("hello = Hello", ""), ("", "hello = こんにちは")] {
            assert!(matches!(
                check_catalogs(en, ja, &[]),
                Err(CatalogCheckError::MissingTranslation { .. })
            ));
        }
        assert!(matches!(
            check_catalogs("hello = First\nhello = Second", "", &[]),
            Err(CatalogCheckError::Duplicate { .. })
        ));
        assert!(matches!(
            check_catalogs("", "hello = {", &[]),
            Err(CatalogCheckError::Invalid { .. })
        ));
    }
}
