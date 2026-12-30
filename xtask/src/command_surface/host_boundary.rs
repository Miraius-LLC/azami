use std::ops::RangeInclusive;

const CATALOG_KEYS: &[&str] = &[
    "-cli-codex-seating-terminal",
    "cli-setup-herdr",
    "cli-setup-herdr-enable",
    "cli-error-setup-herdr-failed",
    "cli-error-setup-herdr-manifest-missing",
    "cli-error-setup-herdr-timeout",
    "cli-error-setup-herdr-exit",
    "cli-error-setup-herdr-connection",
    "cli-error-setup-herdr-status",
    "cli-error-setup-herdr-io",
];

pub(super) fn source_lines(
    path: &str,
    text: &str,
    test_items: &[RangeInclusive<usize>],
) -> Vec<usize> {
    if path == "apps/azami/src/composition.rs"
        || path.starts_with("apps/azami/src/composition/")
        || path.starts_with("apps/server/src/workers/team_directory_tests/")
        || matches!(
            path,
            "apps/azami/src/worker_service/adapter_tests.rs"
                | "apps/azami/src/worker_service/path_tests.rs"
                | "apps/azami/src/worker_service/status_trial.rs"
        )
    {
        return Vec::new();
    }
    violations(text, |number, line| {
        if test_items.iter().any(|item| item.contains(&number)) {
            return true;
        }
        let mut source = line.replace("feature = \"bundled-herdr\"", "");
        if path == "apps/azami/src/main.rs" {
            // The executable registers and connects its bundled adapter.
            for wiring in [
                "azami_plugin_herdr::HerdrPlugin",
                "azami_plugin_herdr::service::ServiceAdapter",
                "azami_plugin_herdr::HerdrWorkerHost",
                "azami_plugin_herdr::HerdrWorkerProvider",
                "configure_herdr_host",
            ] {
                source = source.replace(wiring, "");
            }
        }
        !mentions_herdr(&source)
    })
}

pub(super) fn catalog_lines(path: &str, text: &str) -> Vec<usize> {
    if !matches!(path, "locales/en.ftl" | "locales/ja.ftl") {
        return Vec::new();
    }
    violations(text, |_, line| {
        line.split_once('=')
            .is_some_and(|(key, _)| CATALOG_KEYS.contains(&key.trim()))
    })
}

fn violations(text: &str, allowed: impl Fn(usize, &str) -> bool) -> Vec<usize> {
    text.lines()
        .enumerate()
        .filter_map(|(index, line)| {
            let number = index + 1;
            (mentions_herdr(line) && !allowed(number, line)).then_some(number)
        })
        .collect()
}

fn mentions_herdr(line: &str) -> bool {
    line.as_bytes()
        .windows(5)
        .any(|word| word.eq_ignore_ascii_case(b"herdr"))
}
