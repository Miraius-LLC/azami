use std::collections::HashSet;

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_spanned::Spanned;
use thiserror::Error;

use crate::FormationId;

/// Identifier of a Role within a Formation definition.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RoleId(pub String);

/// A Role defines a seat for a Member in a Run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Role {
    pub id: RoleId,
}

/// Default values for Tasks created in a Run.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct TaskDefaults {
    /// Files a Member may change. An empty list means read-only work.
    pub touching: Vec<String>,
    /// Default acceptance criteria. A Task still needs criteria to close.
    pub acceptance: Vec<String>,
}

/// Formation definition data shared by the file parser and Ledger decoding.
///
/// [`Self::from_toml`] validates user input and reports its source location.
/// Direct construction and deserialization can produce unchecked data.
/// [`crate::Run::start`] validates every definition before building lifecycle
/// state, including when replay starts from a stored Event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormationDefinition {
    pub id: FormationId,
    pub coordinator: RoleId,
    pub roles: Vec<Role>,
    pub task_defaults: TaskDefaults,
}

/// An invalid Formation definition and its one-based source location.
#[derive(Debug, Error)]
#[error("line {line}, column {column}: {message}")]
pub struct FormationParseError {
    pub line: usize,
    pub column: usize,
    message: String,
}

impl FormationParseError {
    fn at(source: &str, offset: usize, message: impl Into<String>) -> Self {
        let offset = source.floor_char_boundary(offset.min(source.len()));
        let prefix = &source[..offset];
        let line = prefix.bytes().filter(|&byte| byte == b'\n').count() + 1;
        let column = prefix
            .rsplit('\n')
            .next()
            .unwrap_or_default()
            .chars()
            .count()
            + 1;

        Self {
            line,
            column,
            message: message.into(),
        }
    }
}

#[derive(Deserialize)]
struct VersionHeader {
    version: Spanned<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFormation {
    #[serde(rename = "version")]
    _version: i64,
    id: Spanned<String>,
    coordinator: Spanned<String>,
    roles: Vec<RawRole>,
    #[serde(default)]
    task_defaults: TaskDefaults,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRole {
    id: Spanned<String>,
}

fn decode<T: DeserializeOwned>(source: &str) -> Result<T, FormationParseError> {
    toml::from_str(source).map_err(|error: toml::de::Error| {
        let offset = error.span().map_or(source.len(), |span| span.start);
        let message = if error
            .message()
            .contains("unknown field `assignment_defaults`")
            && error.message().contains("`task_defaults`")
        {
            "Rename assignment_defaults to task_defaults; keep version = 1"
        } else {
            error.message()
        };
        FormationParseError::at(source, offset, message)
    })
}

enum InvalidDefinition {
    BlankFormationId,
    BlankRoleId(usize),
    DuplicateRoleId(usize),
    UnknownCoordinator,
}

fn validate_definition<'a>(
    id: &str,
    coordinator: &str,
    roles: impl Iterator<Item = &'a str>,
) -> Result<(), InvalidDefinition> {
    if id.trim().is_empty() {
        return Err(InvalidDefinition::BlankFormationId);
    }

    let mut role_ids = HashSet::new();
    for (index, id) in roles.enumerate() {
        if id.trim().is_empty() {
            return Err(InvalidDefinition::BlankRoleId(index));
        }
        if !role_ids.insert(id) {
            return Err(InvalidDefinition::DuplicateRoleId(index));
        }
    }

    if !role_ids.contains(coordinator) {
        return Err(InvalidDefinition::UnknownCoordinator);
    }
    Ok(())
}

impl FormationDefinition {
    /// Parse and validate a version 1 Formation definition from TOML text.
    pub fn from_toml(source: &str) -> Result<Self, FormationParseError> {
        // A newer version may use fields that do not exist in the v1 schema.
        let VersionHeader { version } = decode(source)?;
        if *version.get_ref() != 1 {
            return Err(FormationParseError::at(
                source,
                version.span().start,
                format!(
                    "unsupported Formation version {}; expected 1",
                    version.get_ref()
                ),
            ));
        }

        let raw: RawFormation = decode(source)?;
        validate_definition(
            raw.id.get_ref(),
            raw.coordinator.get_ref(),
            raw.roles.iter().map(|role| role.id.get_ref().as_str()),
        )
        .map_err(|violation| {
            let (field, message) = match violation {
                InvalidDefinition::BlankFormationId => {
                    (&raw.id, "Formation ID must not be blank".into())
                }
                InvalidDefinition::BlankRoleId(index) => {
                    (&raw.roles[index].id, "Role ID must not be blank".into())
                }
                InvalidDefinition::DuplicateRoleId(index) => {
                    let id = &raw.roles[index].id;
                    (id, format!("duplicate Role ID {:?}", id.get_ref()))
                }
                InvalidDefinition::UnknownCoordinator => (
                    &raw.coordinator,
                    format!(
                        "coordinator Role {:?} is not defined",
                        raw.coordinator.get_ref()
                    ),
                ),
            };
            FormationParseError::at(source, field.span().start, message)
        })?;

        Ok(Self {
            id: FormationId(raw.id.into_inner()),
            coordinator: RoleId(raw.coordinator.into_inner()),
            roles: raw
                .roles
                .into_iter()
                .map(|role| Role {
                    id: RoleId(role.id.into_inner()),
                })
                .collect(),
            task_defaults: raw.task_defaults,
        })
    }

    pub(crate) fn is_valid(&self) -> bool {
        validate_definition(
            &self.id.0,
            &self.coordinator.0,
            self.roles.iter().map(|role| role.id.0.as_str()),
        )
        .is_ok()
    }
}
