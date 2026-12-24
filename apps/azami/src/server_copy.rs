use azami_i18n::{Language, MessageValue};

pub fn configure_server(config: azami_server::Config) -> azami_server::Config {
    let mut config = config
        .with_report_header(render_direct_report_header)
        .with_window_task_notice_renderer(window_task_notice);
    config.set_formation_notice_renderer(super::formation_copy::for_server);
    config
}

fn render_direct_report_header(
    tag: &str,
    team: &str,
    task: &str,
    member: &str,
    kind: azami_server::formation::ReportKind,
) -> Option<String> {
    use azami_i18n::{Catalog, Language, MessageValue};
    use azami_server::formation::ReportKind;
    use std::sync::OnceLock;
    static ENGLISH: OnceLock<Option<Catalog>> = OnceLock::new();
    static JAPANESE: OnceLock<Option<Catalog>> = OnceLock::new();
    let language = Language::from_locale(tag).unwrap_or_default();
    let cache = match language {
        Language::English => &ENGLISH,
        Language::Japanese => &JAPANESE,
    };
    let catalog = cache
        .get_or_init(|| azami_cli::product_catalog(language).ok())
        .as_ref()?;
    let mut values = vec![
        ("task", MessageValue::Text(task)),
        ("member", MessageValue::Text(member)),
    ];
    let close;
    let key = match kind {
        ReportKind::Progress => "direct-report-progress",
        ReportKind::Result => {
            close = {
                let mut command = format!("azami task close {}", azami_cli::quote_shell_word(task));
                if !team.is_empty() {
                    command.push_str(&format!(" --team={}", azami_cli::quote_shell_word(team)));
                }
                command
            };
            values.push(("close", MessageValue::Text(&close)));
            "direct-report-result"
        }
    };
    catalog.render(key, &values).ok()
}

pub(super) fn window_task_notice(
    tag: Option<&str>,
    team: &azami_server::formation::RunId,
    member: &azami_server::formation::MemberId,
    task_count: usize,
    tasks: &[&azami_server::formation::TaskId],
) -> Option<String> {
    const KEY: &str = "formation-notice-member-window-missing";
    let language = tag.and_then(Language::from_locale).unwrap_or_default();
    let command = format!(
        "azami member move --team {} {} --help",
        azami_cli::quote_shell_word(&team.0),
        azami_cli::quote_shell_word(&member.0),
    );
    let count = task_count.to_string();
    let remaining = task_count.saturating_sub(5);
    let listed = tasks
        .iter()
        .take(5)
        .map(|task| task.0.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let more = if remaining == 0 {
        String::new()
    } else {
        azami_cli::team_messages::render(
            language,
            "formation-notice-member-window-missing-more",
            &[("remaining", MessageValue::Text(&remaining.to_string()))],
        )
    };
    let body = azami_cli::team_messages::render(
        language,
        KEY,
        &[
            ("member", MessageValue::Text(&member.0)),
            ("count", MessageValue::Text(&count)),
            ("tasks", MessageValue::Text(&listed)),
            ("more", MessageValue::Text(&more)),
            ("command", MessageValue::Text(&command)),
        ],
    );
    (body != KEY).then_some(body)
}
