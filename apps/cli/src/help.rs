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
    localize(command, catalog)
}

fn localize(mut command: Command, catalog: &Catalog) -> Command {
    let key = if command.get_name() == "azami" {
        "cli-about".to_owned()
    } else {
        format!("cli-command-{}", command.get_name())
    };
    if let Ok(about) = catalog.render(&key, &[]) {
        command = command.about(about.clone()).long_about(about);
    }

    let heading = |key| catalog.render(key, &[]);
    if let (Ok(usage), Ok(commands), Ok(arguments), Ok(options)) = (
        heading("cli-heading-usage"),
        heading("cli-heading-commands"),
        heading("cli-heading-arguments"),
        heading("cli-heading-options"),
    ) {
        let mut template = format!("{{before-help}}{{about-with-newline}}\n{usage}: {{usage}}");
        if command.get_subcommands().any(|child| !child.is_hide_set()) {
            template.push_str(&format!("\n\n{commands}:\n{{subcommands}}"));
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

    if command.get_name() == "azami"
        && let Ok(example) = catalog.render("cli-example", &[])
    {
        command = command.after_help(example);
    }

    command
        .mut_args(|arg| {
            let key = format!("cli-option-{}", arg.get_id().as_str().replace('_', "-"));
            match catalog.render(&key, &[]) {
                Ok(help) => arg.help(help.clone()).long_help(help),
                Err(_) => arg,
            }
        })
        .mut_subcommands(|child| localize(child, catalog))
}
