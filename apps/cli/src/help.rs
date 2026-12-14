//! Localize clap metadata while keeping its command and argument definitions.

use azami_i18n::{Catalog, Language};
use clap::{Command, CommandFactory};

use crate::{Cli, catalog::cached_product_catalog};

pub(super) fn command(language: Language) -> Command {
    let Some(catalog) = cached_product_catalog(language) else {
        return Cli::command();
    };
    let mut command = Cli::command();
    command.build();
    localize(command, catalog, None)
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
    if let Ok(about) = catalog.render(&key, &[]) {
        command = command.about(about.clone()).long_about(about);
    }

    command = command.mut_subcommands(|child| localize(child, catalog, Some(&name)));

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
                for name in ["team", "member", "task", "pane", "skills"] {
                    if let Some(child) = command.find_subcommand(name) {
                        let verbs = child
                            .get_subcommands()
                            .filter(|verb| {
                                !verb.is_hide_set()
                                    && (name != "skills" || verb.get_name() == "show")
                            })
                            .map(|verb| verb.get_name())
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
        if command
            .get_arguments()
            .any(|arg| !arg.is_positional() && !arg.is_hide_set())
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
        command = command.after_help(example);
    }

    if parent.is_none() {
        if let Ok(text) = catalog.render("cli-root-long", &[]) {
            command = command.after_long_help(text);
        }
        if let Ok(text) = catalog.render("cli-self-default", &[]) {
            command = command.before_help(text);
        }
    } else if parent == Some("azami") {
        if let Ok(text) = catalog.render("cli-agent-footer", &[]) {
            command = command.after_help(text);
        }
    }
    command = command.next_line_help(true);
    command.mut_args(|arg| {
        let key = format!("cli-option-{}", arg.get_id().as_str().replace('_', "-"));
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
