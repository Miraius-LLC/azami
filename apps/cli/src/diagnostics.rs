//! Safe repair details. Only canonical metadata crosses the parser boundary.

use std::ffi::OsString;

use azami_i18n::{Language, MessageValue};
use clap::{
    Command,
    error::{ContextKind, ContextValue, ErrorKind},
};
use serde::Serialize;

use crate::catalog::cached_product_catalog;

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticReason {
    MissingArgument,
    ConflictingArguments,
    MissingSubcommand,
    UnknownArgument,
    UnknownCommand,
    InvalidValue,
    RemoteCredentialRejected,
    MemberBindingRejected,
    MemberPaneContextMissing,
    MemberObservationUnavailable,
    MemberBindingChanged,
    MemberCallerSessionMismatch,
    MemberPreparationExpired,
    MemberPreparationTimedOut,
    MemberExchangeTimedOut,
    MemberVerificationTimedOut,
}

#[derive(Clone, Debug, Serialize)]
pub struct Diagnostic {
    pub reason: DiagnosticReason,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub arguments: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_position: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub observation_stage: Option<&'static str>,
}

impl Diagnostic {
    pub(crate) fn credential(reason: DiagnosticReason) -> Self {
        Self {
            reason,
            arguments: Vec::new(),
            input_position: None,
            observation_stage: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ArgumentCommand {
    MemberAdd,
    MessageWrite,
    Other,
}

#[derive(Debug)]
pub struct ParseDiagnostic {
    pub(crate) detail: Diagnostic,
    pub(crate) help: String,
    pub(crate) command: ArgumentCommand,
    candidates: Vec<String>,
    value_option: Option<String>,
    pub(crate) missing_target: Option<&'static str>,
    numeric_range: Option<(String, String)>,
    allowed_values: Vec<String>,
}

fn strings(error: &clap::Error, kind: ContextKind) -> Vec<&str> {
    match error.get(kind) {
        Some(ContextValue::String(value)) => vec![value],
        Some(ContextValue::Strings(values)) => values.iter().map(String::as_str).collect(),
        _ => Vec::new(),
    }
}

fn canonical(arg: &clap::Arg) -> String {
    arg.get_long()
        .map_or_else(|| arg.to_string(), |name| format!("--{name}"))
}

/// Inspect a failed invocation, without changing its grammar or retrying it.
/// Stop at the first unrecognized token; never mistake a known option's value
/// for a command. The only retained strings come from clap's command tree.
pub(crate) fn parse(
    error: &clap::Error,
    args: &[OsString],
    root: &Command,
) -> Option<ParseDiagnostic> {
    let mut command = root;
    let mut path = vec![root.get_name()];
    let mut index = 1;
    let mut pending = None;
    let mut positionals = 0;
    let mut trailing = false;
    while let Some(token) = args.get(index).and_then(|arg| arg.to_str()) {
        if token == "--" && !trailing {
            trailing = true;
            index += 1;
            continue;
        }
        if trailing {
            if command.get_positionals().nth(positionals).is_none() {
                break;
            }
            positionals += 1;
            index += 1;
            continue;
        }
        let name = token.split_once('=').map_or(token, |(name, _)| name);
        if let Some(arg) = command.get_arguments().find(|arg| {
            arg.get_long()
                .is_some_and(|long| name == format!("--{long}"))
                || arg
                    .get_short()
                    .is_some_and(|short| name == format!("-{short}"))
        }) {
            index += 1;
            if arg.get_action().takes_values() && !token.contains('=') {
                let count = arg.get_num_args().unwrap_or(1.into());
                // Optional equals-only values consume no following argv token.
                if arg.is_require_equals_set() && count.min_values() == 0 {
                    continue;
                }
                let mut consumed = 0;
                while consumed < count.max_values()
                    && args.get(index).is_some_and(|value| {
                        value == "-" || !value.as_encoded_bytes().starts_with(b"-")
                    })
                {
                    if consumed >= count.min_values()
                        && command.is_subcommand_precedence_over_arg_set()
                        && args[index]
                            .to_str()
                            .is_some_and(|value| command.find_subcommand(value).is_some())
                    {
                        break;
                    }
                    index += 1;
                    consumed += 1;
                }
                if consumed < count.min_values() {
                    pending = Some(arg);
                    break;
                }
            }
        } else if let Some(child) = command.find_subcommand(token) {
            command = child;
            path.push(child.get_name());
            positionals = 0;
            index += 1;
        } else if !token.starts_with('-') && command.get_positionals().nth(positionals).is_some() {
            index += 1;
            positionals += 1;
        } else {
            break;
        }
    }
    let command_kind = match path.as_slice() {
        ["azami", "member", "add"] => ArgumentCommand::MemberAdd,
        ["azami", "message", "write"] => ArgumentCommand::MessageWrite,
        _ => ArgumentCommand::Other,
    };
    let kind = error.kind();
    let reason = match kind {
        ErrorKind::MissingRequiredArgument => DiagnosticReason::MissingArgument,
        ErrorKind::ArgumentConflict if command_kind == ArgumentCommand::MemberAdd => {
            DiagnosticReason::ConflictingArguments
        }
        ErrorKind::ArgumentConflict if command_kind == ArgumentCommand::MessageWrite => {
            let conflicts = |id| {
                command.get_arguments().any(|arg| {
                    arg.get_id() == id
                        && strings(error, ContextKind::InvalidArg)
                            .into_iter()
                            .chain(strings(error, ContextKind::PriorArg))
                            .any(|value| value == arg.to_string() || value == canonical(arg))
                })
            };
            if !conflicts("command_id") || !(conflicts("destination") || conflicts("member")) {
                return None;
            }
            DiagnosticReason::ConflictingArguments
        }
        ErrorKind::MissingSubcommand | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand => {
            DiagnosticReason::MissingSubcommand
        }
        ErrorKind::UnknownArgument => DiagnosticReason::UnknownArgument,
        ErrorKind::InvalidSubcommand => DiagnosticReason::UnknownCommand,
        ErrorKind::InvalidValue
        | ErrorKind::ValueValidation
        | ErrorKind::TooFewValues
        | ErrorKind::WrongNumberOfValues => DiagnosticReason::InvalidValue,
        _ => return None,
    };
    let known: Vec<_> = strings(error, ContextKind::InvalidArg)
        .into_iter()
        .filter_map(|value| {
            command
                .get_arguments()
                .find(|arg| value == arg.to_string() || value == canonical(arg))
        })
        .collect();
    let unknown = matches!(
        reason,
        DiagnosticReason::UnknownArgument | DiagnosticReason::UnknownCommand
    );
    let arguments = if unknown {
        Vec::new()
    } else {
        known.iter().map(|arg| canonical(arg)).collect()
    };
    let candidates = strings(error, ContextKind::SuggestedArg)
        .into_iter()
        .filter_map(|value| {
            command
                .get_arguments()
                .find(|arg| arg.get_long() == Some(value) || canonical(arg) == value)
                .map(canonical)
        })
        .chain(
            strings(error, ContextKind::SuggestedSubcommand)
                .into_iter()
                .filter_map(|value| {
                    command
                        .get_subcommands()
                        .find(|child| child.get_name() == value)
                        .map(|child| child.get_name().to_owned())
                }),
        )
        .collect();
    let value_arg = pending.or_else(|| known.first().copied());
    let numeric_range = value_arg.and_then(numeric_range);
    let allowed_values = value_arg
        .and_then(|arg| arg.get_value_parser().possible_values())
        .into_iter()
        .flatten()
        .filter(|value| !value.is_hide_set())
        .map(|value| value.get_name().to_owned())
        .collect();
    let value_option = value_arg
        .filter(|arg| {
            arg.get_action().takes_values()
                && arg.get_long().is_some()
                && (numeric_range.is_some() || (pending.is_some() && is_prose(arg)))
        })
        .map(canonical);
    let missing_target = (kind == ErrorKind::MissingRequiredArgument)
        .then(|| {
            strings(error, ContextKind::InvalidArg)
                .into_iter()
                .find_map(|value| {
                    match value {
                        "<TASK>" => return Some("TASK"),
                        "<MEMBER>" => return Some("MEMBER"),
                        "<ROLE[@LABEL]>" => return Some("ROLE[@LABEL]"),
                        _ => {}
                    }
                    if !value.starts_with('<') || !value.contains('|') {
                        return None;
                    }
                    ["--team", "--member", "--task", "--add", "--move"]
                        .into_iter()
                        .find(|flag| {
                            value.split('|').any(|part| {
                                part.trim_start_matches('<')
                                    .starts_with(&format!("{flag} "))
                            })
                        })
                })
        })
        .flatten();
    Some(ParseDiagnostic {
        missing_target,
        detail: Diagnostic {
            reason,
            arguments,
            input_position: unknown.then_some(index).filter(|index| *index < args.len()),
            observation_stage: None,
        },
        command: command_kind,
        help: format!("{} --help", path.join(" ")),
        candidates,
        value_option,
        numeric_range,
        allowed_values,
    })
}

// IDs, paths, addresses and enums are not prose even when represented by String.
fn is_prose(arg: &clap::Arg) -> bool {
    matches!(
        arg.get_id().as_str(),
        "summary" | "acceptance" | "cancel_reason"
    ) && arg.get_value_parser().possible_values().is_none()
        && arg.get_value_parser().type_id() == std::any::TypeId::of::<String>()
}

fn numeric_range(arg: &clap::Arg) -> Option<(String, String)> {
    let ty = arg.get_value_parser().type_id();
    let max = if ty == std::any::TypeId::of::<u64>()
        || ty == std::any::TypeId::of::<std::num::NonZeroU64>()
    {
        u64::MAX.to_string()
    } else if ty == std::any::TypeId::of::<u32>()
        || ty == std::any::TypeId::of::<std::num::NonZeroU32>()
    {
        u32::MAX.to_string()
    } else {
        return None;
    };
    // Verify fixed bounds against the actual parser, including custom ranges.
    // This never retries the user's invocation or dispatches a command. If its
    // bounds cannot be established, prefer help to an invented numeric range.
    let accepts = |value: &str| {
        Command::new("numeric-shape")
            .arg(clap::Arg::new("value").value_parser(arg.get_value_parser().clone()))
            .try_get_matches_from(["numeric-shape", value])
            .is_ok()
    };
    let min = if accepts("0") {
        "0"
    } else if accepts("1") {
        "1"
    } else {
        return None;
    };
    accepts(&max).then(|| (min.into(), max))
}

pub(crate) fn render(language: Language, key: &str, values: &[(&str, MessageValue<'_>)]) -> String {
    let render = |language| cached_product_catalog(language)?.render(key, values).ok();
    render(language)
        .or_else(|| render(Language::English))
        .unwrap_or_else(|| "Invalid command arguments.".to_owned())
}

impl ParseDiagnostic {
    pub(crate) fn message(&self, language: Language) -> String {
        let names = self.detail.arguments.join(", ");
        let position = self
            .detail
            .input_position
            .map(|value| value.to_string())
            .unwrap_or_default();
        let key = match self.detail.reason {
            DiagnosticReason::MissingArgument if names.is_empty() => "cli-repair-missing-command",
            DiagnosticReason::MissingArgument => "cli-repair-missing",
            DiagnosticReason::MissingSubcommand => "cli-repair-missing-subcommand",
            DiagnosticReason::UnknownCommand => "cli-repair-command",
            DiagnosticReason::UnknownArgument => "cli-repair-option",
            _ => "cli-repair-value",
        };
        let mut message = render(
            language,
            key,
            &[
                ("arguments", MessageValue::Text(&names)),
                ("position", MessageValue::Text(&position)),
            ],
        );
        if let Some(option) = &self.value_option {
            let key = if self.numeric_range.is_some() {
                "cli-repair-integer"
            } else {
                "cli-repair-equals"
            };
            message.push(' ');
            message.push_str(&render(
                language,
                key,
                &[
                    (
                        "minimum",
                        MessageValue::Text(self.numeric_range.as_ref().map_or("", |(min, _)| min)),
                    ),
                    ("option", MessageValue::Text(option)),
                    (
                        "maximum",
                        MessageValue::Text(self.numeric_range.as_ref().map_or("", |(_, max)| max)),
                    ),
                ],
            ));
        }
        if !self.allowed_values.is_empty() {
            message.push(' ');
            message.push_str(&render(
                language,
                "cli-repair-allowed-values",
                &[(
                    "values",
                    MessageValue::Text(&self.allowed_values.join(", ")),
                )],
            ));
        }
        if !self.candidates.is_empty() {
            let candidate = self.candidates.join(", ");
            message.push(' ');
            message.push_str(&render(
                language,
                "cli-repair-candidate",
                &[("candidate", MessageValue::Text(&candidate))],
            ));
        }
        message
    }
}

#[cfg(test)]
mod tests;
