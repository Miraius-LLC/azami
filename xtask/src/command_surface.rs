//! Stage 1 command-surface policy (the single owner of scope and exclusions).
//!
//! The command table at the start of rename-run-to-team/design.md is authoritative:
//! forms in that table must not be forbidden. In particular, member add remains valid.
//! Scan tracked Markdown/FTL, skill YAML, and production
//! Rust strings under apps/packages/domain. Rust tests, test-only items, fixtures,
//! and tooling sources are not published instructions and are excluded.
//! Historical exclusions: docs/experiments, docs/reviews, archived OpenSpec changes,
//! versioned docs/release records older than the workspace's current base version,
//! and CHANGELOG sections after Unreleased. The named pre-cutover designs below
//! retain their original syntax as implementation history; rename-run-to-team is
//! their authoritative replacement, not a competing CLI contract. All other/new
//! OpenSpec changes, current help/skill/delivery designs and all production guidance
//! are checked. Completed task checklist lines retain historical spelling.
//! This list does not exclude an arbitrary future change.
//! Upgrade instructions may name old commands only in the pre-upgrade inspection
//! section and the left column of the explicit old-to-new mapping. The new column
//! and all post-upgrade commands remain checked. No global inline bypass exists.
//! Match complete command tokens, not ordinary words or identifier substrings.
//! Bare multiword forms require code/table context in Markdown; explicit azami
//! invocations and removed flags are checked everywhere. FTL/Rust strings are
//! already presentation contexts. Check bare `inbox` in displayed guidance,
//! excluding Fluent variables, Rust documentation prose, and direct log and
//! panic messages. Rust literals passed indirectly to output remain candidates.
//! The azami rendered_help integration test checks the executable's help using
//! the same matching rules.
//! Private values are checked in all tracked Markdown, Fluent, and skill YAML,
//! including historical guidance. Diagnostics identify the form without the value.
//! The host boundary also checks identifiers and comments in product Rust and
//! keeps the shared catalog's existing Herdr labels explicit.
use std::{collections::BTreeSet, fs, path::Path};
use syn::{
    spanned::Spanned,
    visit::{self, Visit},
};

mod host_boundary;
mod matching;
mod private_values;

use matching::{matches, rendered_line_forms, scan_presentation};

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("Could not read command surfaces: {0}")]
    Io(#[from] std::io::Error),
    #[error("Could not list command surfaces with git ls-files")]
    Git,
    #[error("Invalid workspace version or source encoding")]
    Configuration,
    #[error("Could not parse Rust surface {path}: {error}")]
    Rust { path: String, error: syn::Error },
}

#[derive(Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Finding {
    path: String,
    line: usize,
    form: &'static str,
    kind: FindingKind,
}

#[derive(Debug, Eq, Ord, PartialEq, PartialOrd)]
enum FindingKind {
    RemovedCommand,
    PrivateValue,
    HostProductReference,
}

fn release_version(path: &str) -> Option<Vec<u64>> {
    let version = path.strip_circumfix("docs/release/v", ".md")?;
    let parts = version
        .split('-')
        .map(str::parse)
        .collect::<Result<Vec<u64>, _>>()
        .ok()?;
    (parts.len() == 3).then_some(parts)
}

const SUPERSEDED_COMMAND_DESIGNS: &[&str] = &[
    "add-message-delivery",
    "add-server-client",
    "cancel-formation-assignments",
    "discover-member-identity",
    "explain-cli-mistakes",
    "expose-formation-cli",
    "organize-cli-by-noun",
    "record-manual-integration",
    "rename-assignment-to-task",
    "seated-run-commands",
    "show-run-member-status",
    "wait-for-task-reports",
];

fn included(path: &str, current_release: &str) -> bool {
    if let Some(change) = path
        .strip_prefix("openspec/changes/")
        .and_then(|p| p.split('/').next())
        && SUPERSEDED_COMMAND_DESIGNS.contains(&change)
    {
        return false;
    }

    if [
        "docs/experiments/",
        "docs/reviews/",
        "openspec/changes/archive/",
    ]
    .iter()
    .any(|prefix| path.starts_with(prefix))
    {
        return false;
    }
    if let (Some(candidate), Some(current)) =
        (release_version(path), release_version(current_release))
        && candidate < current
    {
        return false;
    }
    if public_text(path) {
        return true;
    }
    ["apps/", "packages/", "domain/"]
        .iter()
        .any(|prefix| path.starts_with(prefix))
        && path.ends_with(".rs")
        && !path
            .split('/')
            .any(|part| matches!(part, "tests" | "fixtures" | "tests.rs"))
}

fn public_text(path: &str) -> bool {
    path.ends_with(".md")
        || path.ends_with(".ftl")
        || (path.contains("/skills/") && (path.ends_with(".yaml") || path.ends_with(".yml")))
}

fn scan_private_text(path: &str, text: &str) -> impl Iterator<Item = Finding> {
    text.lines().enumerate().flat_map(move |(index, line)| {
        private_values::forms(line)
            .into_iter()
            .map(move |form| Finding {
                path: path.into(),
                line: index + 1,
                form,
                kind: FindingKind::PrivateValue,
            })
    })
}

fn scan_text(path: &str, text: &str) -> Vec<Finding> {
    let mut findings = Vec::new();
    let mut fenced = false;
    let mut unreleased = path != "CHANGELOG.md";
    let mut section = "";
    for (index, original_line) in text.lines().enumerate() {
        if original_line.starts_with("## ") {
            section = original_line;
        }
        if path.starts_with("openspec/")
            && path.ends_with("/tasks.md")
            && original_line.trim_start().starts_with("- [x]")
        {
            continue;
        }
        if path == "openspec/changes/group-help-by-purpose/design.md"
            && section.starts_with("## Historical context")
        {
            continue;
        }
        if path == "docs/operations/upgrade-v0-0-3.md"
            && section == "## 2. Resolve old operations before changing the CLI"
        {
            continue;
        }
        let line = if path == "docs/operations/upgrade-v0-0-3.md"
            && section == "## 4. Install matching v0.0.3 builds"
            && original_line.starts_with('|')
        {
            original_line.splitn(3, '|').nth(2).unwrap_or(original_line)
        } else {
            original_line
        };

        if path == "CHANGELOG.md" && line.starts_with("## ") {
            if line == "## Unreleased" || line == "## [Unreleased]" {
                unreleased = true;
            } else if unreleased {
                break;
            }
        }
        if !unreleased {
            continue;
        }
        if line.trim_start().starts_with("```") || line.trim_start().starts_with("~~~") {
            fenced.toggle();
        }
        let context = !path.ends_with(".md") || fenced || line.trim_start().starts_with('|');
        let mut found = if path.ends_with(".ftl") || path.starts_with("<rendered help ") {
            rendered_line_forms(line)
        } else {
            matches(line, context)
        };
        if !context {
            for span in line.split('`').skip(1).step_by(2) {
                found.extend(matches(span, true));
            }
        }
        findings.extend(found.into_iter().map(|form| Finding {
            path: path.into(),
            line: index + 1,
            form,
            kind: FindingKind::RemovedCommand,
        }));
    }
    findings
}

fn test_only(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path()
            .segments
            .last()
            .is_some_and(|segment| segment.ident == "test")
            || (attr.path().is_ident("cfg")
                && attr
                    .parse_args::<syn::Meta>()
                    .is_ok_and(|meta| requires_test(&meta)))
    })
}

fn requires_test(meta: &syn::Meta) -> bool {
    match meta {
        syn::Meta::Path(path) => path.is_ident("test"),
        syn::Meta::List(list) => {
            let Ok(children) = list.parse_args_with(
                syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
            ) else {
                return false;
            };
            if list.path.is_ident("all") {
                children.iter().any(requires_test)
            } else if list.path.is_ident("any") {
                !children.is_empty() && children.iter().all(requires_test)
            } else {
                false
            }
        }
        _ => false,
    }
}

struct Strings {
    values: Vec<(String, usize, bool)>,
    test_items: Vec<std::ops::RangeInclusive<usize>>,
}
impl<'ast> Visit<'ast> for Strings {
    fn visit_item(&mut self, item: &'ast syn::Item) {
        let attrs: &[syn::Attribute] = match item {
            syn::Item::Const(v) => &v.attrs,
            syn::Item::Enum(v) => &v.attrs,
            syn::Item::Fn(v) => &v.attrs,
            syn::Item::Impl(v) => &v.attrs,
            syn::Item::Mod(v) => &v.attrs,
            syn::Item::Static(v) => &v.attrs,
            syn::Item::Struct(v) => &v.attrs,
            syn::Item::Trait(v) => &v.attrs,
            syn::Item::Type(v) => &v.attrs,
            syn::Item::Use(v) => &v.attrs,
            syn::Item::Macro(v) => &v.attrs,
            _ => &[],
        };
        if test_only(attrs) {
            let span = item.span();
            self.test_items.push(span.start().line..=span.end().line);
        } else {
            visit::visit_item(self, item);
        }
    }
    fn visit_lit_str(&mut self, value: &'ast syn::LitStr) {
        self.values
            .push((value.value(), value.span().start().line, true));
    }
    // format!/clap attributes contain token trees, not expression AST children.
    fn visit_macro(&mut self, value: &'ast syn::Macro) {
        let diagnostic = value.path.segments.last().is_some_and(|segment| {
            [
                "log",
                "trace",
                "debug",
                "info",
                "warn",
                "error",
                "event",
                "panic",
                "todo",
                "unimplemented",
                "unreachable",
                "assert",
                "assert_eq",
                "assert_ne",
                "debug_assert",
                "debug_assert_eq",
                "debug_assert_ne",
            ]
            .iter()
            .any(|name| segment.ident == *name)
        });
        self.tokens(value.tokens.clone(), !diagnostic);
    }
    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if (call.method == "expect" || call.method == "expect_err")
            && call.args.len() == 1
            && let Some(syn::Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(text),
                ..
            })) = call.args.first()
        {
            self.visit_expr(&call.receiver);
            self.values
                .push((text.value(), text.span().start().line, false));
        } else {
            visit::visit_expr_method_call(self, call);
        }
    }
    fn visit_attribute(&mut self, value: &'ast syn::Attribute) {
        if value.path().is_ident("doc")
            && let syn::Meta::NameValue(doc) = &value.meta
            && let syn::Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(text),
                ..
            }) = &doc.value
        {
            self.values
                .push((text.value(), text.span().start().line, false));
        } else if let syn::Meta::List(list) = &value.meta {
            self.tokens(list.tokens.clone(), true);
        } else {
            visit::visit_attribute(self, value);
        }
    }
}
impl Strings {
    fn tokens(&mut self, tokens: proc_macro2::TokenStream, displayed: bool) {
        for token in tokens {
            match token {
                proc_macro2::TokenTree::Group(group) => self.tokens(group.stream(), displayed),
                proc_macro2::TokenTree::Literal(lit) => {
                    if let Ok(value) = syn::parse_str::<syn::LitStr>(&lit.to_string()) {
                        self.values
                            .push((value.value(), lit.span().start().line, displayed));
                    }
                }
                _ => {}
            }
        }
    }
}

fn scan_rust(path: &str, text: &str) -> Result<Vec<Finding>, Error> {
    let parsed = syn::parse_file(text).map_err(|error| Error::Rust {
        path: path.into(),
        error,
    })?;
    let mut strings = Strings {
        values: Vec::new(),
        test_items: Vec::new(),
    };
    strings.visit_file(&parsed);
    let mut findings = BTreeSet::new();
    findings.extend(host_findings(
        path,
        host_boundary::source_lines(path, text, &strings.test_items),
    ));
    for (value, line, displayed) in strings.values {
        let mut forms = matches(&value, true);
        if displayed {
            scan_presentation(&value, &mut forms);
        }
        for form in forms {
            findings.insert(Finding {
                path: path.into(),
                line,
                form,
                kind: FindingKind::RemovedCommand,
            });
        }
    }
    Ok(findings.into_iter().collect())
}

fn host_findings(path: &str, lines: Vec<usize>) -> impl Iterator<Item = Finding> {
    lines.into_iter().map(|line| Finding {
        path: path.into(),
        line,
        form: "Herdr",
        kind: FindingKind::HostProductReference,
    })
}

fn collect(root: &Path) -> Result<Vec<Finding>, Error> {
    let manifest: toml::Value = toml::from_str(&fs::read_to_string(root.join("Cargo.toml"))?)
        .map_err(|_| Error::Configuration)?;
    let version = manifest["workspace"]["package"]["version"]
        .as_str()
        .ok_or(Error::Configuration)?;
    let current = format!(
        "docs/release/v{}.md",
        version
            .split('-')
            .next()
            .ok_or(Error::Configuration)?
            .replace('.', "-")
    );
    let output = crate::git_environment::command("git")
        .current_dir(root)
        .args(["ls-files", "--cached", "-z"])
        .output()?;
    if !output.status.success() {
        return Err(Error::Git);
    }
    let names = std::str::from_utf8(&output.stdout).map_err(|_| Error::Configuration)?;
    let mut findings = BTreeSet::new();
    for path in names.split_terminator('\0') {
        let check_commands = included(path, &current);
        let check_private_values = public_text(path);
        let source = root.join(path);
        if !(check_commands || check_private_values) || !source.exists() {
            continue;
        }
        let text = fs::read_to_string(source)?;
        if check_private_values {
            findings.extend(scan_private_text(path, &text));
        }
        if check_commands {
            findings.extend(if path.ends_with(".rs") {
                scan_rust(path, &text)?
            } else {
                let mut findings = scan_text(path, &text);
                findings.extend(host_findings(
                    path,
                    host_boundary::catalog_lines(path, &text),
                ));
                findings
            });
        }
    }
    Ok(findings.into_iter().collect())
}

pub fn check(root: &Path) -> bool {
    match collect(root) {
        Ok(findings) => {
            for finding in &findings {
                let description = match finding.kind {
                    FindingKind::RemovedCommand => "removed command form",
                    FindingKind::PrivateValue => "private value in public text",
                    FindingKind::HostProductReference => {
                        "host-specific reference outside the adapter boundary"
                    }
                };
                eprintln!(
                    "{}:{}: {description} `{}`",
                    finding.path, finding.line, finding.form
                );
            }
            eprintln!(
                "Command surface: {} findings (one per file/line/form). Policy: xtask/src/command_surface.rs",
                findings.len()
            );
            findings.is_empty()
        }
        Err(error) => {
            eprintln!("Command surface: {error}");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn host_references_stay_in_the_terminal_adapter_boundary() {
        let rust = r#"
#[cfg(feature = "bundled-herdr")]
fn wire() {}
#[cfg(test)]
mod fixture { use herdr::test_only; }
use azami_plugin_herdr::HerdrWorkerHost;
// Read HERDR_PANE_ID from the shell.
use azami_plugin_herdr::HerdrWorkerHost; // Restart Herdr here.
"#;
        let host_lines = |path| {
            scan_rust(path, rust)
                .unwrap()
                .into_iter()
                .filter(|finding| finding.kind == FindingKind::HostProductReference)
                .map(|finding| finding.line)
                .collect::<Vec<_>>()
        };
        assert_eq!(host_lines("apps/worker/src/session.rs"), [6, 7, 8]);
        assert_eq!(host_lines("apps/azami/src/main.rs"), [7, 8]);
        assert_eq!(host_lines("apps/azami/src/owned_worker/unix.rs"), [6, 7, 8]);
        assert_eq!(
            host_lines("apps/azami/src/owned_worker/windows.rs"),
            [6, 7, 8]
        );
        assert!(host_lines("apps/azami/src/composition.rs").is_empty());
        assert_eq!(
            host_boundary::catalog_lines(
                "locales/en.ftl",
                "-cli-codex-seating-terminal = Herdr plugin\nunrelated = Herdr"
            ),
            [2]
        );
    }

    #[test]
    fn scope_preserves_history_but_checks_current_material() {
        let current = "docs/release/v0-0-3.md";
        for path in [
            "README.md",
            current,
            "docs/release/candidate-template.md",
            "docs/release/v0-0-4.md",
            "locales/en.ftl",
            "apps/cli/assets/skills/a/SKILL.md",
            "apps/worker/src/delivery.rs",
            "openspec/changes/rename-run-to-team/design.md",
        ] {
            assert!(included(path, current), "{path}");
        }
        for path in [
            "docs/release/v0-0-2.md",
            "docs/reviews/a.md",
            "docs/experiments/a.md",
            "openspec/changes/archive/a/spec.md",
            "apps/cli/src/tests.rs",
            "apps/cli/tests/parser.rs",
            "xtask/src/command_surface.rs",
        ] {
            assert!(!included(path, current), "{path}");
        }
    }
    #[test]
    fn cutover_exclusions_do_not_hide_new_guidance() {
        assert!(!included(
            "openspec/changes/expose-formation-cli/design.md",
            "docs/release/v0-0-3.md"
        ));
        assert!(included(
            "openspec/changes/a-new-change/design.md",
            "docs/release/v0-0-3.md"
        ));
        let upgrade = "## 2. Resolve old operations before changing the CLI\nazami run status --run old\n## 4. Install matching v0.0.3 builds\n| run status | azami team show |\n| run start | azami run start |\nazami inbox\n";
        let found = scan_text("docs/operations/upgrade-v0-0-3.md", upgrade);
        assert_eq!(found.len(), 2);
        assert!(found.iter().any(|f| f.form == "run start"));
        assert!(found.iter().any(|f| f.form == "azami inbox"));
        assert!(!scan_text("README.md", "azami inbox").is_empty());
    }

    #[test]
    fn rendered_help_and_catalogs_reject_the_expanded_legacy_surface() {
        let text = "--vacate --reseat --as-team\nmember self\nmember coordinator\ntask report\n--team <RUN>\nRun";
        for path in ["<rendered help en team --help>", "locales/ja.ftl"] {
            assert_eq!(scan_text(path, text).len(), 8);
        }
    }

    #[test]
    fn presentation_catches_bare_inbox_without_matching_internal_names() {
        let text = "cli-inbox-more = Check inbox for more.\ncli-task = inbox を確認してください。\ncli-delivery = { $inbox }\ncli-key = recovery_details_in_inbox\ncli-current = azami task list\n";
        let findings = scan_text("locales/ja.ftl", text);
        assert_eq!(
            findings
                .iter()
                .map(|finding| (finding.line, finding.form))
                .collect::<Vec<_>>(),
            [(1, "inbox"), (2, "inbox")]
        );
        assert_eq!(
            scan_text("<rendered help en>", "Check inbox.")[0].form,
            "inbox"
        );
        let rust = r#"
/// Read the Member's inbox.
fn explain() { let _ = "See inbox for recovery details."; let _ = "azami task list"; }
fn logs() { tracing::warn!("Claude Code inbox socket"); log::error!("Broken inbox socket"); }
fn invariants() { result.expect("Check the inbox socket"); panic!("Invalid inbox socket"); }
fn output() { eprintln!("See inbox for recovery details."); }
/// Example: azami inbox
fn old_example() {}
"#;
        assert_eq!(
            scan_rust("apps/cli/src/example.rs", rust)
                .unwrap()
                .iter()
                .map(|finding| (finding.line, finding.form))
                .collect::<Vec<_>>(),
            [(3, "inbox"), (6, "inbox"), (7, "azami inbox")]
        );
    }

    #[test]
    fn an_instruction_to_run_azami_is_not_the_retired_noun() {
        let text = "hint = Run azami setup again.\nold = Run ended.";
        let findings = scan_text("locales/en.ftl", text);
        assert_eq!(
            findings
                .iter()
                .map(|finding| (finding.line, finding.form))
                .collect::<Vec<_>>(),
            [(2, "Run")]
        );
    }

    #[test]
    fn complete_tokens_avoid_ordinary_prose_and_keep_canonical_commands() {
        for text in [
            "run",
            "Run a task",
            "run status checks",
            "member addition",
            "azami member add builder@one",
            "azami task read",
            "--runtime",
            "--run-id",
            "some_azami report",
            "azami::report",
            "azami/report",
            "run/status",
        ] {
            assert!(matches(text, false).is_empty(), "{text}");
        }
        for &form in matching::REMOVED {
            assert!(matches(form, true).contains(form));
        }
        for text in [
            "azami report --kind result",
            "azami inbox",
            "azami run status",
            "--run=example",
            "--as-member='member-1'",
        ] {
            assert!(!matches(text, false).is_empty(), "{text}");
        }
    }
    #[test]
    fn markdown_context_and_changelog_history() {
        let text = "# Changelog\n## Unreleased\nRun status checks.\nUse `run status`.\n```sh\nmember current\n```\n## 0.0.2\nazami inbox --run=x\n";
        assert_eq!(scan_text("CHANGELOG.md", text).len(), 2);
    }
    #[test]
    fn rust_reads_templates_but_not_rejection_tests() {
        let text = r###"
fn help() { println!("azami inbox"); let _ = r#"azami report --run=x"#; }
#[cfg(test)] mod tests { fn rejects() { let _ = "azami run status --as-member=x"; } }
#[test] fn rejects() { let _ = "member current"; }
fn after_tests() { let _ = "task reports"; }
"###;
        let found = scan_rust("apps/cli/src/help.rs", text).unwrap();
        assert_eq!(found.len(), 4);
        assert!(!found.iter().any(|f| f.form == "--as-member"));
    }
    #[test]
    fn checks_tracked_working_tree_text_and_skips_local_files() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let git = |args: &[&str]| {
            assert!(
                crate::git_test_support::isolated_command("git")
                    .current_dir(root)
                    .args(args)
                    .status()
                    .unwrap()
                    .success()
            );
        };
        git(&["init", "-q"]);
        fs::write(
            root.join("Cargo.toml"),
            "[workspace.package]\nversion = \"0.0.3-dev\"\n",
        )
        .unwrap();
        fs::write(root.join("README.md"), "azami task list\n").unwrap();
        fs::write(root.join(".gitignore"), "ignored.md\n").unwrap();
        git(&["add", "Cargo.toml", "README.md", ".gitignore"]);

        fs::write(root.join("ignored.md"), "azami report\n").unwrap();
        fs::write(root.join("local.md"), "azami report\n").unwrap();
        let nested = root.join(".claude/worktrees/another-change/docs");
        fs::create_dir_all(&nested).unwrap();
        fs::write(nested.join("guide.md"), "azami inbox\n").unwrap();

        let findings = collect(root).unwrap();
        assert!(findings.is_empty(), "{findings:?}");
        fs::write(root.join("README.md"), "azami inbox\n").unwrap();
        assert_eq!(
            collect(root).unwrap(),
            [Finding {
                path: "README.md".into(),
                line: 1,
                form: "azami inbox",
                kind: FindingKind::RemovedCommand,
            }]
        );
    }
    #[test]
    fn private_values_cover_tracked_history_without_scanning_local_notes() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let git = || {
            let mut command = crate::git_test_support::isolated_command("git");
            command.current_dir(root);
            command
        };
        assert!(git().args(["init", "-q"]).status().unwrap().success());

        fs::write(
            root.join("Cargo.toml"),
            "[workspace.package]\nversion = \"0.0.3-dev\"\n",
        )
        .unwrap();
        fs::create_dir_all(root.join("docs/reviews")).unwrap();
        fs::write(
            root.join("docs/reviews/record.md"),
            "azami inbox\nSample: sample-host.internal\n",
        )
        .unwrap();
        fs::write(
            root.join("local-notes.md"),
            "Sample: /home/sample-account/file\n",
        )
        .unwrap();
        assert!(
            git()
                .args(["add", "docs/reviews/record.md"])
                .status()
                .unwrap()
                .success()
        );

        let findings = collect(root).unwrap();
        assert_eq!(
            findings,
            [Finding {
                path: "docs/reviews/record.md".into(),
                line: 2,
                form: "private hostname",
                kind: FindingKind::PrivateValue,
            }]
        );
    }

    #[test]
    fn canonical_table_never_contains_a_forbidden_form() {
        let design = fs::read_to_string(
            crate::workspace_root()
                .join("openspec/changes/archive/2026-12-24-rename-run-to-team/design.md"),
        )
        .unwrap();
        let table = design.split("## Hidden input aliases").next().unwrap();
        let mut commands = 0;
        for line in table.lines().filter(|line| line.starts_with("| ")) {
            let command = line.split('|').nth(1).unwrap().trim();
            assert!(
                matches(command, true).is_empty(),
                "canonical command: {command}"
            );
            commands += 1;
        }
        assert!(commands > 10);
    }
    #[test]
    fn composite_test_configuration_is_excluded_without_hiding_production() {
        let source = r#"
#[cfg(all(test, target_os = "macos"))] mod tests { fn old() { let _ = "azami report"; } }
#[tokio::test] async fn rejects() { let _ = "azami inbox"; }
#[cfg(any(test, target_os = "macos"))] fn production() { let _ = "azami inbox"; }
"#;
        let findings = scan_rust("apps/cli/src/help.rs", source).unwrap();
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].line, 4);
    }
}
