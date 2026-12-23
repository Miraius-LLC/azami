//! Localize clap metadata while keeping its command and argument definitions.

use azami_i18n::{Catalog, Language};
use clap::Command;

use crate::{catalog::cached_product_catalog, command_definition};

pub(super) fn command(language: Language) -> Command {
    let Some(catalog) = cached_product_catalog(language) else {
        return command_definition();
    };
    let mut command = localize(command_definition(), catalog, None);
    command.build();
    command
}

const OBJECTS: &[(&str, &[&str])] = &[
    ("team", &["create", "show", "list", "close", "rename"]),
    (
        "member",
        &[
            "show",
            "list",
            "add",
            "delete",
            "move",
            "rebind",
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            "restart",
        ],
    ),
    (
        "task",
        &["create", "list", "write", "read", "wait", "close", "cancel"],
    ),
    ("message", &["write", "read", "list"]),
    ("pane", &["list"]),
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    ("agent", &["create"]),
    ("skills", &["read", "show"]),
];

pub(super) fn topic_parser() -> clap::builder::PossibleValuesParser {
    use clap::builder::PossibleValue;
    clap::builder::PossibleValuesParser::new([
        PossibleValue::new("team"),
        PossibleValue::new("member"),
        PossibleValue::new("task"),
        PossibleValue::new("message"),
        PossibleValue::new("pane"),
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        PossibleValue::new("agent"),
        PossibleValue::new("skills"),
        PossibleValue::new("server"),
        PossibleValue::new("worker"),
        PossibleValue::new("hooks"),
        PossibleValue::new("config"),
        PossibleValue::new("plugin"),
        PossibleValue::new("operator"),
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
        (Some("team" | "member" | "task" | "message"), _) => {
            format!("cli-command-{}-{name}", parent.unwrap())
        }
        (Some("agent"), "create") => "cli-command-agent-create".to_owned(),
        (Some("skills" | "operator" | "plugin"), _) => {
            format!("cli-command-{}-{name}", parent.unwrap())
        }
        (None, "azami") => "cli-about".to_owned(),
        (Some("hooks"), "install") => "cli-command-install-hooks".to_owned(),
        (Some("hooks"), "uninstall") => "cli-command-uninstall-hooks".to_owned(),
        (Some("server"), "start") => "cli-command-server-start".to_owned(),
        (Some("server"), "admin") => "cli-command-server-admin".to_owned(),
        (Some("admin"), _) => format!("cli-command-server-admin-{name}"),
        (Some("worker"), "start") => "cli-command-worker-start".to_owned(),
        (Some("config"), "show") => "cli-command-config-show".to_owned(),
        (Some("worker"), "install" | "status" | "restart" | "uninstall") => {
            format!("cli-command-worker-{name}")
        }
        _ => format!("cli-command-{name}"),
    };
    let required_group: Option<(&str, &[&str])> = match (parent, name.as_str()) {
        (Some("task"), "create") => Some(("required_member_target", &["member", "member_option"])),
        (Some("task"), "close" | "cancel") => {
            Some(("required_task_target", &["task", "task_option"]))
        }
        (Some("member"), "add") => Some(("required_member_batch", &["entries", "add", "new_role"])),
        (Some("member"), "delete") => Some(("required_member_batch", &["entries", "member"])),
        (Some("member"), "move") => Some(("required_member_batch", &["entries", "moves"])),
        (Some("team"), "close" | "abandon-input") => {
            Some(("required_team_target", &["team_positional", "run"]))
        }
        _ => None,
    };
    if let Some((group, arguments)) = required_group {
        command = command.group(
            clap::ArgGroup::new(group)
                .args(arguments.iter().copied())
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
            } else if matches!(name.as_str(), "hooks" | "skills" | "plugin") {
                template.push_str(&format!("\n\n{commands}:\n"));
                let mut children: Vec<_> = command
                    .get_subcommands()
                    .filter(|child| !child.is_hide_set())
                    .collect();
                children.sort_by_key(|child| (child.get_display_order(), child.get_name()));
                for child in children {
                    let aliases = child.get_all_aliases().collect::<Vec<_>>();
                    let name = child.get_name();
                    let title = if aliases.is_empty() {
                        name.to_owned()
                    } else {
                        format!("{name} ({})", aliases.join(", "))
                    };
                    if let Some(about) = child.get_about() {
                        template.push_str(&format!("  {title:<24} {about}\n"));
                    } else {
                        template.push_str(&format!("  {title}\n"));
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
        (Some("message"), "write") => Some("cli-example-message-write"),
        (Some("message"), "read") => Some("cli-example-message-read"),
        (Some("team"), "list") => Some("cli-example-team-list-message"),
        (Some("team"), "create") => Some("cli-example-team-create"),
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
    if parent == Some("member") && name == "add" {
        if let Ok(examples) = catalog.render("cli-examples-member-add", &[]) {
            command = command.before_help(format!("{examples}\n\n"));
        }
        if let Ok(details) = catalog.render("cli-example-member-add", &[]) {
            command = command.after_long_help(details);
        }
    }

    if parent.is_none() {
        if let Ok(text) = catalog.render("cli-root-long", &[]) {
            command = command.after_long_help(text);
        }
        if let (Ok(defaults), Ok(shape)) = (
            catalog.render("cli-self-default", &[]),
            catalog.render("cli-root-shape", &[]),
        ) {
            command = command.before_help(format!("{defaults}\n{shape}"));
        }
    } else if parent == Some("azami")
        && let Ok(text) = catalog.render("cli-agent-footer", &[])
    {
        if let Ok(details) = catalog.render(&format!("cli-details-{name}"), &[]) {
            command = command.after_long_help(format!("{details}\n\n{text}"));
        }
        command = command.after_help(text);
    }
    if let Ok(help) = catalog.render("cli-option-help", &[]) {
        command = command.disable_help_flag(true).arg(
            clap::Arg::new("help")
                .short('h')
                .long("help")
                .action(clap::ArgAction::Help)
                .display_order(usize::MAX)
                .help(help),
        );
    }
    command = command.next_line_help(true);
    command.mut_args(|arg| {
        let arg = if arg.get_id() == "json" {
            arg.display_order(usize::MAX - 1)
        } else {
            arg
        };
        let id = arg.get_id().as_str();
        let target = arg
            .get_value_names()
            .and_then(|names| names.first())
            .map(|name| name.as_str());
        let suffix = match target {
            _ if parent == Some("member") && name == "rebind" => match id {
                "target" => "rebind-target",
                "team" => "rebind-team",
                "operator" => "rebind-operator",
                "command_id" => "rebind-command-id",
                "member" => "member",
                _ => id,
            },
            Some("MEMBER")
                if matches!(
                    (parent, name.as_str()),
                    (Some("message"), "write")
                        | (Some("task"), "create")
                        | (Some("member"), "show")
                ) =>
            {
                "message-member"
            }
            _ if parent == Some("agent") && name == "create" && id == "team" => "agent-create-team",
            _ if parent == Some("agent") && name == "create" && id == "member" => {
                "agent-create-member"
            }
            _ if parent == Some("agent") && name == "create" && id == "arguments" => {
                "agent-create-arguments"
            }
            _ if parent == Some("task") && name == "wait" && id == "after" => "task-wait-after",
            _ if parent == Some("task") && name == "wait" && id == "timeout" => "task-wait-timeout",
            _ if parent == Some("task") && name == "wait" && id == "progress" => {
                "task-wait-progress"
            }
            _ if parent == Some("task") && name == "read" && id == "history" => "task-read-history",
            _ if parent == Some("worker") && name == "join" && id == "code" => "worker-join-code",
            _ if parent == Some("message") && name == "list" && id == "sent" => "message-list-sent",
            _ if parent == Some("message") && name == "list" && id == "undelivered" => {
                "message-list-undelivered"
            }
            Some("NAME-OR-ID" | "TEAM") => "team",
            Some("TEAM-ID") => "run",
            Some("MEMBER") => "member",
            Some("TASK")
                if parent == Some("task") && matches!(name.as_str(), "read" | "write" | "wait") =>
            {
                "task-reference"
            }
            Some("TASK") => "task",
            Some("DESTINATION") if parent == Some("message") && name == "write" => {
                "message-destination"
            }
            Some("MESSAGE") if parent == Some("message") && name == "read" => "message-id",
            Some("ROLE@LABEL") if id == "entries" => "add",
            Some("ROLE=MEMBER") => "move-entry",
            _ if id == "page_size" && parent == Some("team") => "team-page-size",
            _ if id == "page_size" && parent == Some("message") => "message-page-size",
            _ if id == "command_id" && parent == Some("task") && name == "create" => {
                "task-create-command-id"
            }
            _ if id == "command_id" && parent == Some("message") && name == "write" => {
                "message-command-id"
            }
            _ if id == "command_id" && parent == Some("member") && name == "restart" => {
                "restart-command-id"
            }
            _ if id == "after" && parent == Some("task") && name == "list" => "task-list-after",
            _ if id == "server" && name == "trust-export" => "trust-export-origin",
            _ if id == "file" && name == "trust-import" => "trust-import-file",
            _ if id == "server" && name == "recover" => "recover-origin",
            _ if id == "yes" && name == "setup" => "setup-yes",
            _ if id == "agent" && name == "setup" => "setup-agent",
            _ if id == "agent" && name == "install" && parent == Some("hooks") => {
                "hooks-install-agent"
            }
            _ if id == "all" && parent == Some("task") && name == "list" => "task-list-all",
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
        for (name, verb) in [
            ("setup", None),
            ("server", None),
            ("server", Some("trust-export")),
            ("worker", Some("trust-import")),
            ("login", None),
            ("approve", None),
            ("worker", None),
            ("hooks", None),
            ("config", None),
            ("plugin", None),
            ("operator", None),
            ("skills", None),
        ] {
            let command = root.find_subcommand_mut(name).and_then(|child| match verb {
                Some(verb) => child.find_subcommand_mut(verb),
                None => Some(child),
            });
            if let Some(command) = command {
                text.push_str(&command.render_long_help().to_string());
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
    fn installation_aliases_share_canonical_actions_and_help_rows() {
        for language in [Language::English, Language::Japanese] {
            let cli = command(language);
            for object in ["hooks", "skills", "plugin"] {
                for (alias, canonical) in [
                    ("add", "install"),
                    ("update", "install"),
                    ("remove", "uninstall"),
                ] {
                    let parsed = cli
                        .clone()
                        .try_get_matches_from(
                            ["azami", object, alias]
                                .into_iter()
                                .chain((object == "plugin").then_some("fixture")),
                        )
                        .unwrap();
                    assert_eq!(
                        parsed.subcommand_matches(object).unwrap().subcommand_name(),
                        Some(canonical)
                    );
                }
                assert!(
                    cli.clone()
                        .try_get_matches_from(
                            ["azami", object, "delete"]
                                .into_iter()
                                .chain((object == "plugin").then_some("fixture")),
                        )
                        .is_err()
                );
                let help = topic(language, Some(object));
                for row in ["install (add, update)", "uninstall (remove)"] {
                    assert_eq!(
                        help.lines()
                            .filter(|line| line.trim_start().starts_with(row))
                            .count(),
                        1,
                        "{help}"
                    );
                }
            }
            for args in [
                ["azami", "skills", "status", "--json"],
                ["azami", "skills", "show", "member"],
                ["azami", "hooks", "show", "--json"],
                ["azami", "config", "plugin", "--help"],
            ] {
                assert_ne!(
                    cli.clone().try_get_matches_from(args).unwrap_err().kind(),
                    clap::error::ErrorKind::DisplayHelp
                );
            }
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn server_admin_cancel_help_targets_enrollment_in_both_languages() {
        for (language, enrollment, task) in [
            (
                Language::English,
                "enrollment attempt",
                "Cancel an explicit Task",
            ),
            (Language::Japanese, "登録の試行", "明示した Task を取り消し"),
        ] {
            let cli = command(language);
            let admin = cli
                .clone()
                .try_get_matches_from(["azami", "server", "admin", "cancel", "--help"])
                .unwrap_err()
                .to_string();
            assert!(
                admin.contains(enrollment) && !admin.contains(task),
                "{admin}"
            );
            assert!(admin.contains("<ATTEMPT_ID>"), "{admin}");
            let task_help = cli
                .try_get_matches_from(["azami", "task", "cancel", "--help"])
                .unwrap_err()
                .to_string();
            assert!(
                task_help.contains(task) && !task_help.contains(enrollment),
                "{task_help}"
            );
        }
    }

    #[test]
    fn japanese_help_explains_delivery_queries_and_plugin_actions() {
        let cli = command(Language::Japanese);
        for (path, expected) in [
            (
                "message list",
                &["最新の配送状況", "送信済み", "配送の成否が不明"][..],
            ),
            ("task wait", &["待機全体の期限", "未確認の Progress"]),
            ("task read", &["台帳の記録順"]),
            ("worker join", &["承認コードを使って"]),
            ("plugin install", &["有効にするか、設定を修復"]),
            ("plugin uninstall", &["管理対象の登録を削除"]),
        ] {
            let help = cli
                .clone()
                .try_get_matches_from(
                    ["azami"]
                        .into_iter()
                        .chain(path.split_whitespace())
                        .chain(["--help"]),
                )
                .unwrap_err()
                .to_string();
            for text in expected {
                assert!(help.contains(text), "{path}: {help}");
            }
        }
    }

    #[test]
    fn team_create_help_shows_enrolled_worker_creation_first() {
        let example = "azami team create example --formation formation.toml --seat lead=lead@lead";
        for (language, direction) in [
            (Language::English, "ready agent pane with no seat"),
            (Language::Japanese, "まだ席のないエージェントの窓"),
        ] {
            let cli = command(language);
            let help = cli
                .clone()
                .try_get_matches_from(["azami", "team", "create", "--help"])
                .unwrap_err()
                .to_string();
            assert!(help.contains(direction), "{help}");
            assert!(help.contains(example), "{help}");
            assert!(
                !help.contains("azami team create example --operator"),
                "{help}"
            );
            cli.try_get_matches_from(example.split_whitespace())
                .unwrap();
        }
    }

    #[test]
    fn object_help_and_root_inventory_follow_the_same_verb_order() {
        for language in [Language::English, Language::Japanese] {
            let mut root = command(language);
            let short = root.render_help().to_string();
            let long = root.render_long_help().to_string();
            assert!(!short.contains("docs/configuration.md"), "{short}");
            assert!(long.contains("docs/configuration.md"), "{long}");
            assert_eq!(short.matches("azami --help").count(), 1, "{short}");
            assert!(!long.contains("azami --help"), "{long}");
            for (object, verb) in [("team", "show"), ("task", "list")] {
                let text = root
                    .clone()
                    .try_get_matches_from(["azami", object, verb, "--help"])
                    .unwrap_err()
                    .to_string();
                assert!(
                    text.find("--json").unwrap() < text.find("-h, --help").unwrap(),
                    "{text}"
                );
                if object == "team" {
                    assert_eq!(
                        text.matches("azami team show --team team-id").count(),
                        1,
                        "{text}"
                    );
                }
            }
            for &(object, verbs) in OBJECTS {
                assert!(
                    short.lines().any(|line| {
                        let line = line.trim();
                        line.strip_prefix(object)
                            .is_some_and(|values| values.trim() == verbs.join(", "))
                    }),
                    "{object}: {short}"
                );
                let compact = root
                    .find_subcommand_mut(object)
                    .unwrap()
                    .render_help()
                    .to_string();
                let help = topic(language, Some(object));
                let marker = if language == Language::English {
                    "Targets and authority"
                } else {
                    "対象と権限"
                };
                assert!(!compact.contains(marker), "{compact}");
                assert!(help.contains(marker), "{help}");
                if object == "task" {
                    let (_, details) = help.split_once(marker).unwrap();
                    let guidance = match language {
                        Language::English => [
                            "list shows the Team's open Tasks",
                            "wait without Task IDs watches all of them",
                            "Close and cancel require explicit Task IDs.",
                        ],
                        Language::Japanese => [
                            "list は Team の未完了 Task を表示",
                            "wait は Task ID を省くとその全件を待ちます",
                            "close、cancel の Task ID は明示してください",
                        ],
                    };
                    for sentence in guidance {
                        assert!(details.contains(sentence), "{help}");
                    }
                    for obsolete in [
                        "wait, close and cancel require explicit Tasks",
                        "wait、close、cancel の Task は明示してください",
                    ] {
                        assert!(!details.contains(obsolete), "{help}");
                    }
                    let example: Vec<_> = details
                        .lines()
                        .map(str::trim)
                        .filter(|line| line.starts_with("azami task "))
                        .collect();
                    assert_eq!(
                        example,
                        [
                            "azami task list --team TEAM",
                            "azami task read TASK --team TEAM"
                        ],
                        "{help}"
                    );
                    for invocation in example {
                        root.clone()
                            .try_get_matches_from(invocation.split_whitespace())
                            .unwrap();
                    }
                }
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
