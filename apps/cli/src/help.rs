//! Localize clap metadata while keeping its command and argument definitions.

use azami_i18n::{Catalog, Language};
use clap::{Command, CommandFactory};

use crate::{Cli, catalog::cached_product_catalog};

pub(super) fn command(language: Language) -> Command {
    let Some(catalog) = cached_product_catalog(language) else {
        return Cli::command();
    };
    let mut command = localize(Cli::command(), catalog, None);
    command.build();
    command
}

const OBJECTS: &[(&str, &[&str])] = &[
    ("team", &["create", "show", "list", "close"]),
    ("member", &["show", "list", "add", "delete", "move"]),
    (
        "task",
        &["create", "list", "write", "read", "wait", "close", "cancel"],
    ),
    ("pane", &["list"]),
    ("skills", &["show"]),
];

pub(super) fn topic_parser() -> clap::builder::PossibleValuesParser {
    use clap::builder::PossibleValue;
    clap::builder::PossibleValuesParser::new([
        PossibleValue::new("team"),
        PossibleValue::new("member"),
        PossibleValue::new("task"),
        PossibleValue::new("pane"),
        PossibleValue::new("skills"),
        PossibleValue::new("server"),
        PossibleValue::new("worker"),
        PossibleValue::new("hooks"),
        PossibleValue::new("config"),
        PossibleValue::new("setup"),
        PossibleValue::new("teams").hide(true),
        PossibleValue::new("members").hide(true),
        PossibleValue::new("tasks").hide(true),
        PossibleValue::new("panes").hide(true),
    ])
}

fn localize(mut command: Command, catalog: &Catalog, parent: Option<&str>) -> Command {
    let name = command.get_name().to_owned();
    let key = match (parent, name.as_str()) {
        (Some("team" | "member" | "task"), _) => format!("cli-command-{}-{name}", parent.unwrap()),
        (Some("skills"), _) => format!("cli-command-skills-{name}"),
        (None, "azami") => "cli-about".to_owned(),
        (Some("hooks"), "install") => "cli-command-install-hooks".to_owned(),
        (Some("hooks"), "uninstall") => "cli-command-uninstall-hooks".to_owned(),
        (Some("server"), "start") => "cli-command-server-start".to_owned(),
        (Some("worker"), "start") => "cli-command-worker-start".to_owned(),
        (Some("worker"), "install" | "status" | "restart" | "uninstall") => {
            format!("cli-command-worker-{name}")
        }
        _ => format!("cli-command-{name}"),
    };
    if let Some((group, arguments)) = match (parent, name.as_str()) {
        (Some("task"), "create") => Some(("required_member_target", ["member", "member_option"])),
        (Some("task"), "close" | "cancel") => {
            Some(("required_task_target", ["task", "task_option"]))
        }
        (Some("task"), "wait") => Some(("required_task_target", ["tasks", "task_option"])),
        (Some("member"), "add") => Some(("required_member_batch", ["entries", "add"])),
        (Some("member"), "delete") => Some(("required_member_batch", ["entries", "member"])),
        (Some("member"), "move") => Some(("required_member_batch", ["entries", "moves"])),
        (Some("team"), "close" | "abandon-input") => {
            Some(("required_team_target", ["team_positional", "run"]))
        }
        _ => None,
    } {
        command = command.group(
            clap::ArgGroup::new(group)
                .args(arguments)
                .required(true)
                .multiple(true),
        );
    }
    if let Ok(about) = catalog.render(&key, &[]) {
        command = command.about(about);
    }

    command = command.mut_subcommands(|child| {
        let order = OBJECTS
            .iter()
            .find(|(object, _)| *object == name)
            .and_then(|(_, verbs)| verbs.iter().position(|verb| *verb == child.get_name()));
        let child = if let Some(order) = order {
            child.display_order(order)
        } else {
            child
        };
        localize(child, catalog, Some(&name))
    });

    let heading = |key| catalog.render(key, &[]);
    if let (Ok(usage), Ok(commands), Ok(arguments), Ok(options)) = (
        heading("cli-heading-usage"),
        heading("cli-heading-commands"),
        heading("cli-heading-arguments"),
        heading("cli-heading-options"),
    ) {
        let mut template = format!("{{before-help}}{{about-with-newline}}\n{usage}: {{usage}}");
        if command.get_subcommands().any(|child| !child.is_hide_set()) {
            if parent.is_none() {
                template.push_str(&format!("\n\n{commands}:\n"));
                for &(name, verbs) in OBJECTS {
                    if let Some(child) = command.find_subcommand(name) {
                        let verbs = verbs
                            .iter()
                            .filter(|verb| child.find_subcommand(verb).is_some())
                            .copied()
                            .collect::<Vec<_>>()
                            .join(", ");
                        template.push_str(&format!("  {name:<12} {verbs}\n"));
                    }
                }
            } else {
                template.push_str(&format!("\n\n{commands}:\n{{subcommands}}"));
            }
        }
        if command.get_positionals().any(|arg| !arg.is_hide_set()) {
            template.push_str(&format!("\n\n{arguments}:\n{{positionals}}"));
        }
        if parent.is_some()
            && (!command.is_disable_help_flag_set()
                || command
                    .get_arguments()
                    .any(|arg| !arg.is_positional() && !arg.is_hide_set()))
        {
            template.push_str(&format!("\n\n{options}:\n{{options}}"));
        }
        template.push_str("{after-help}\n");
        command = command.help_template(template);
    }

    let example_key = match (parent, name.as_str()) {
        (None, "azami") => Some("cli-root-short"),
        (Some("task"), "create") => Some("cli-example-task-create"),
        (Some("member"), "add") => Some("cli-example-member-add"),
        (Some("team"), "show") => Some("cli-example-status"),
        _ => None,
    };
    if let Some(key) = example_key
        && let Ok(example) = catalog.render(key, &[])
    {
        command = if parent.is_none() {
            command.after_help(example)
        } else {
            command.after_long_help(example)
        };
    }

    if parent.is_none() {
        if let Ok(text) = catalog.render("cli-root-long", &[]) {
            command = command.after_long_help(text);
        }
        if let Ok(text) = catalog.render("cli-self-default", &[]) {
            command = command.before_help(text);
        }
    } else if parent == Some("azami")
        && let Ok(text) = catalog.render("cli-agent-footer", &[])
    {
        command = command.after_help(text);
    }
    if let Ok(help) = catalog.render("cli-option-help", &[]) {
        command = command.disable_help_flag(true).arg(
            clap::Arg::new("help")
                .short('h')
                .long("help")
                .action(clap::ArgAction::Help)
                .help(help),
        );
    }
    command = command.next_line_help(true);
    command.mut_args(|arg| {
        let id = arg.get_id().as_str();
        let target = arg
            .get_value_names()
            .and_then(|names| names.first())
            .map(|name| name.as_str());
        let suffix = match target {
            Some("TEAM") => "team",
            Some("MEMBER") => "member",
            Some("TASK") => "task",
            Some("ROLE@LABEL") if id == "entries" => "add",
            Some("ROLE=MEMBER") => "move-entry",
            _ if id == "page_size" && parent == Some("team") => "team-page-size",
            _ => id,
        };
        let key = format!("cli-option-{}", suffix.replace('_', "-"));
        match catalog.render(&key, &[]) {
            Ok(help) => arg.help(help.clone()).long_help(help),
            Err(_) => arg,
        }
    })
}

/// Render help from the same localized tree without operational configuration.
pub(super) fn topic(language: Language, topic: Option<&str>) -> String {
    let mut root = command(language);
    if topic == Some("setup") {
        let mut text = String::new();
        for name in ["server", "worker", "hooks", "config", "skills"] {
            if let Some(child) = root.find_subcommand_mut(name) {
                text.push_str(&child.render_long_help().to_string());
                text.push('\n');
            }
        }
        text.push_str("azami team abandon-input --help\n");
        return text;
    }
    let canonical = match topic {
        Some("teams") => Some("team"),
        Some("members") => Some("member"),
        Some("tasks") => Some("task"),
        Some("panes") => Some("pane"),
        value => value,
    };
    if let Some(child) = canonical.and_then(|name| root.find_subcommand_mut(name)) {
        child.render_long_help().to_string()
    } else {
        root.render_long_help().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn object_help_and_root_inventory_follow_the_same_verb_order() {
        for language in [Language::English, Language::Japanese] {
            let mut root = command(language);
            let short = root.render_help().to_string();
            let long = root.render_long_help().to_string();
            assert!(!short.contains("docs/configuration.md"), "{short}");
            assert!(long.contains("docs/configuration.md"), "{long}");
            assert!(!short.contains("azami --help"), "{short}");
            for &(object, verbs) in OBJECTS {
                assert!(
                    short.lines().any(|line| {
                        let line = line.trim();
                        line.strip_prefix(object)
                            .is_some_and(|values| values.trim() == verbs.join(", "))
                    }),
                    "{object}: {short}"
                );
                let help = topic(language, Some(object));
                let positions: Vec<_> = verbs
                    .iter()
                    .map(|verb| {
                        help.lines()
                            .position(|line| line.split_whitespace().next() == Some(verb))
                            .unwrap_or_else(|| panic!("{verb}: {help}"))
                    })
                    .collect();
                assert!(positions.windows(2).all(|pair| pair[0] < pair[1]), "{help}");
            }
        }
    }
}
