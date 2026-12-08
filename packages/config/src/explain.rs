use std::{borrow::Cow, collections::BTreeMap, num::NonZeroU64, path::PathBuf};

use serde::Serialize;

use crate::{
    CheckMode, CheckRule, CredentialSource, FileLayer, Origin, Resolved, ResolvedSettings,
    resolve::GUIDANCE_ROLES, schema::is_public_origin,
};

/// Public values from a resolved snapshot, with declared locks shown separately.
#[derive(Debug, Default, Serialize)]
pub struct ConfigExplanation<'a> {
    pub settings: BTreeMap<Cow<'a, str>, ExplainedSetting<'a>>,
    pub locks: Vec<ExplainedLock<'a>>,
    /// Only the selected kind is public, never a credential or its identifier.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credential_source: Option<CredentialSource>,
}

#[derive(Debug, Serialize)]
pub struct ExplainedSetting<'a> {
    pub value: PublicValue<'a>,
    pub source: ExplainedSource<'a>,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum PublicValue<'a> {
    Text(Cow<'a, str>),
    Boolean(bool),
    Integer(u64),
    Rules(&'a [CheckRule]),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(into = "&'static str")]
pub enum SourceKind {
    Default,
    Option,
    Environment,
    File,
    Global,
    Server,
    Repository,
    Formation,
    Lock,
}

impl SourceKind {
    /// The stable source identifier used in public output.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Option => "option",
            Self::Environment => "environment",
            Self::File => "file",
            Self::Global => "global",
            Self::Server => "server",
            Self::Repository => "repository",
            Self::Formation => "formation",
            Self::Lock => "lock",
        }
    }
}

impl From<SourceKind> for &'static str {
    fn from(kind: SourceKind) -> Self {
        kind.as_str()
    }
}

#[derive(Debug, Serialize)]
pub struct ExplainedSource<'a> {
    pub kind: SourceKind,
    /// The registered input name or the key within the source file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identifier: Option<Cow<'a, str>>,
    /// The source file, when the value came from a file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<Cow<'a, str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layer: Option<&'static str>,
}

/// A declaration in the current context. This does not certify enforcement.
#[derive(Debug, Serialize)]
pub struct ExplainedLock<'a> {
    pub key: &'a str,
    pub source: ExplainedSource<'a>,
}

impl ResolvedSettings<'_> {
    /// Explain the effective public values without accessing raw configuration,
    /// credential inputs, or another process's settings.
    pub fn explain(&self) -> ConfigExplanation<'_> {
        let mut report = ConfigExplanation::default();
        report.setting("lang", self.lang.as_ref(), Scope::Setting);
        if let Some(url) = &self.server_url
            && is_public_origin(&url.value)
        {
            report.entry(
                "server_url".into(),
                text(url.value.as_str()),
                url.origin,
                Scope::Setting,
            );
        }
        report.setting(
            "client.unary_deadline_ms",
            Some(&self.unary_deadline_ms),
            Scope::Setting,
        );
        report.setting(
            "delivery.deadline_ms",
            Some(&self.delivery_deadline_ms),
            Scope::Setting,
        );
        report.setting(
            "delivery.allow_herdr",
            Some(&self.allow_herdr),
            Scope::Setting,
        );

        let workflow = &self.workflow;
        let scope = Scope::Workflow;
        report.setting(
            "language.communication",
            workflow.communication.as_ref(),
            scope,
        );
        report.setting("language.artifact", workflow.artifact.as_ref(), scope);
        report.setting("formation.definition", workflow.definition.as_ref(), scope);
        report.setting("guidance.on_seat", workflow.on_seat.as_ref(), scope);
        report.setting(
            "guidance.assignment_rules",
            workflow.assignment_rules.as_ref(),
            scope,
        );
        report.setting("shipping.automatic", Some(&workflow.automatic), scope);
        report.setting(
            "shipping.checks.full_suite",
            workflow.full_suite.as_ref(),
            scope,
        );

        for (role, value) in &workflow.roles {
            report.entry(
                format!("{GUIDANCE_ROLES}.{role}").into(),
                (&value.value).into(),
                value.origin,
                scope,
            );
        }
        for (change_type, value) in &workflow.required_review {
            report.entry(
                format!("shipping.review.required_by_change_type.{change_type}").into(),
                (&value.value).into(),
                value.origin,
                scope,
            );
        }
        if let Some(mode) = &workflow.check_mode {
            let (key, value) = match &mode.value {
                CheckMode::Selector(selector) => ("shipping.checks.selector", text(selector)),
                CheckMode::Rules(rules) => ("shipping.checks.rules", PublicValue::Rules(rules)),
            };
            report.entry(key.into(), value, mode.origin, scope);
        }
        if let Some(locks) = &workflow.locked_keys {
            report.locks.extend(locks.value.iter().map(|key| {
                let mut source =
                    ExplainedSource::new("policy.locked_keys".into(), locks.origin, scope);
                source.kind = SourceKind::Lock;
                ExplainedLock { key, source }
            }));
        }
        report
    }
}

#[derive(Clone, Copy)]
enum Scope {
    Setting,
    Workflow,
}

impl<'a> ConfigExplanation<'a> {
    fn setting<T>(&mut self, key: &'static str, value: Option<&'a Resolved<'a, T>>, scope: Scope)
    where
        &'a T: Into<PublicValue<'a>>,
    {
        if let Some(value) = value {
            self.entry(key.into(), (&value.value).into(), value.origin, scope);
        }
    }

    fn entry(
        &mut self,
        key: Cow<'a, str>,
        value: PublicValue<'a>,
        origin: Origin<'a>,
        scope: Scope,
    ) {
        let source = ExplainedSource::new(key.clone(), origin, scope);
        self.settings
            .insert(key, ExplainedSetting { value, source });
    }
}

impl<'a> ExplainedSource<'a> {
    fn new(key: Cow<'a, str>, origin: Origin<'a>, scope: Scope) -> Self {
        match origin {
            Origin::Default => Self::named(SourceKind::Default, None),
            Origin::Environment(name) => Self::named(SourceKind::Environment, Some(name.into())),
            Origin::Option(GUIDANCE_ROLES) => Self::named(SourceKind::Option, Some(key)),
            Origin::Option(name) => Self::named(SourceKind::Option, Some(name.into())),
            Origin::File(layer, path) => {
                let (kind, name) = match (layer, scope) {
                    (FileLayer::System, Scope::Workflow) => (SourceKind::Global, "system"),
                    (FileLayer::User, Scope::Workflow) => (SourceKind::Global, "user"),
                    (FileLayer::System, Scope::Setting) => (SourceKind::File, "system"),
                    (FileLayer::User, Scope::Setting) => (SourceKind::File, "user"),
                    (FileLayer::Deployment, _) => (SourceKind::Server, "deployment"),
                    (FileLayer::Repository, _) => (SourceKind::Repository, "repository"),
                    (FileLayer::Formation, _) => (SourceKind::Formation, "formation"),
                };
                Self {
                    kind,
                    identifier: Some(key),
                    path: Some(path.to_string_lossy()),
                    layer: Some(name),
                }
            }
        }
    }

    fn named(kind: SourceKind, identifier: Option<Cow<'a, str>>) -> Self {
        Self {
            kind,
            identifier,
            path: None,
            layer: None,
        }
    }
}

fn text(value: &str) -> PublicValue<'_> {
    PublicValue::Text(value.into())
}

impl<'a> From<&'a String> for PublicValue<'a> {
    fn from(value: &'a String) -> Self {
        text(value)
    }
}

impl<'a> From<&'a PathBuf> for PublicValue<'a> {
    fn from(value: &'a PathBuf) -> Self {
        Self::Text(value.to_string_lossy())
    }
}

impl From<&bool> for PublicValue<'_> {
    fn from(value: &bool) -> Self {
        Self::Boolean(*value)
    }
}

impl From<&NonZeroU64> for PublicValue<'_> {
    fn from(value: &NonZeroU64) -> Self {
        Self::Integer(value.get())
    }
}
