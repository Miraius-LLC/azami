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
                for (advanced, heading) in [
                    (false, commands),
                    (
                        true,
                        catalog
                            .render("cli-heading-advanced", &[])
                            .unwrap_or_else(|_| "Advanced".into()),
                    ),
                ] {
                    template.push_str(&format!("\n\n{heading}:\n"));
                    for child in command.get_subcommands().filter(|child| {
                        !child.is_hide_set()
                            && (child.get_display_order() >= 100 && child.get_display_order() < 200)
                                == advanced
                    }) {
                        template.push_str(&format!(
                            "  {:<12} {}\n",
                            child.get_name(),
                            child
                                .get_about()
                                .map(ToString::to_string)
                                .unwrap_or_default()
                        ));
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
        (None, "azami") => Some("cli-example"),
        (Some("task"), "create") => Some("cli-example-task-create"),
        (Some("member"), "add") => Some("cli-example-member-add"),
        (Some("run"), "status") => Some("cli-example-status"),
        _ => None,
    };
    if let Some(key) = example_key
        && let Ok(example) = catalog.render(key, &[])
    {
        command = command.after_help(example);
    }

    command.mut_args(|arg| {
        let key = format!("cli-option-{}", arg.get_id().as_str().replace('_', "-"));
        match catalog.render(&key, &[]) {
            Ok(help) => arg.help(help.clone()).long_help(help),
            Err(_) => arg,
        }
    })
}
