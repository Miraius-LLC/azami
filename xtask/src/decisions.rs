//! Render the release index from the individual improvement decisions.

use serde::Deserialize;
use std::fmt::Write as _;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

const TABLE_MARKER: &str = "<!-- Generated decision table -->";
const TOPIC_TABLE_MARKER: &str = "<!-- Generated topic decisions -->";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Decision {
    date: String,
    area: String,
    title: String,
    status: Status,
    experiment: String,
    result: String,
    reason: String,
    details: Option<String>,
    topic: Option<String>,
    kind: Option<Kind>,
    evidence: Option<Evidence>,
    revisit_when: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Kind {
    Performance,
    Correctness,
    Operations,
    Baseline,
    Verification,
    Diagnosis,
    Reproducibility,
    Design,
}

impl Kind {
    fn label(&self) -> &'static str {
        match self {
            Self::Performance => "Performance",
            Self::Correctness => "Correctness",
            Self::Operations => "Operations",
            Self::Baseline => "Baseline",
            Self::Verification => "Verification",
            Self::Diagnosis => "Diagnosis",
            Self::Reproducibility => "Reproducibility",
            Self::Design => "Design",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Evidence {
    baseline: Option<String>,
    candidate: Option<String>,
    environment: Option<String>,
    samples: Option<String>,
    aa_spread: Option<String>,
    sha256: Option<String>,
}

impl Evidence {
    fn fields(&self) -> String {
        [
            ("Baseline", self.baseline.as_deref()),
            ("Candidate", self.candidate.as_deref()),
            ("Environment", self.environment.as_deref()),
            ("Samples", self.samples.as_deref()),
            ("A/A spread", self.aa_spread.as_deref()),
            ("SHA-256", self.sha256.as_deref()),
        ]
        .into_iter()
        .filter_map(|(label, value)| value.map(|value| format!("{label}: {}", cell(value))))
        .collect::<Vec<_>>()
        .join("<br>")
    }
}

#[derive(Clone, Copy, Deserialize, Eq, PartialEq)]
enum Status {
    Adopted,
    Declined,
    #[serde(rename = "On hold")]
    OnHold,
    #[serde(rename = "In progress")]
    InProgress,
}

const SECTIONS: [(Status, &str); 4] = [
    (Status::Adopted, "Adopted"),
    (Status::Declined, "Declined"),
    (Status::OnHold, "On hold"),
    (Status::InProgress, "In progress"),
];

fn read_record(path: &Path) -> io::Result<Decision> {
    let content = fs::read_to_string(path)?;
    let mut lines = content.lines();
    let header = match lines.next() {
        Some("+++") => {
            let mut header = String::new();
            for line in lines {
                if line == "+++" {
                    return toml::from_str(&header).map_err(|error| {
                        io::Error::new(
                            io::ErrorKind::InvalidData,
                            format!("Invalid decision in {}: {error}", path.display()),
                        )
                    });
                }
                header.push_str(line);
                header.push('\n');
            }
            "Missing closing +++"
        }
        _ => "Missing opening +++",
    };
    Err(io::Error::new(
        io::ErrorKind::InvalidData,
        format!("{header} in {}", path.display()),
    ))
}

fn load(directory: &Path) -> io::Result<Vec<(PathBuf, Decision)>> {
    let mut records = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_file()
            && path.extension().is_some_and(|extension| extension == "md")
            && entry.file_name() != "README.md"
        {
            records.push((path.clone(), read_record(&path)?));
        }
    }
    records.sort_by(|(path_a, a), (path_b, b)| b.date.cmp(&a.date).then(path_a.cmp(path_b)));
    Ok(records)
}

fn cell(value: &str) -> String {
    value
        .replace('|', "&#124;")
        .lines()
        .collect::<Vec<_>>()
        .join("<br>")
}

fn render(intro: &str, records: &[(PathBuf, Decision)], topic: Option<&str>) -> String {
    let marker = if topic.is_some() {
        TOPIC_TABLE_MARKER
    } else {
        TABLE_MARKER
    };
    let mut output = format!("{intro}{marker}\n");
    let decision_prefix = if topic.is_some() {
        "../decisions/"
    } else {
        "./"
    };
    for (status, heading) in SECTIONS {
        write!(
            output,
            "\n## {heading}\n\n| Date | Area | Kind | Improvement | Experiment and conditions | Evidence | Result | Rationale or revisit condition | Details |\n| --- | --- | --- | --- | --- | --- | --- | --- | --- |\n"
        )
        .expect("writing to String cannot fail");
        for (path, decision) in records.iter().filter(|(_, decision)| {
            decision.status == status && (topic.is_none() || decision.topic.as_deref() == topic)
        }) {
            let name = path
                .file_name()
                .expect("decision has a file name")
                .to_string_lossy();
            let title = cell(&decision.title).replace(']', "\\]");
            let evidence = decision.evidence.as_ref().map(Evidence::fields);
            let details = if topic.is_some() && decision.details.is_some() {
                format!("[See decision record]({decision_prefix}{name})")
            } else {
                cell(decision.details.as_deref().unwrap_or("—"))
            };
            writeln!(
                output,
                "| {} | {} | {} | [{title}]({decision_prefix}{name}) | {} | {} | {} | {} | {details} |",
                cell(&decision.date),
                cell(&decision.area),
                decision.kind.as_ref().map(Kind::label).unwrap_or("—"),
                cell(&decision.experiment),
                evidence.as_deref().filter(|fields| !fields.is_empty()).unwrap_or("—"),
                cell(&decision.result),
                cell(&decision.reason),
            )
            .expect("writing to String cannot fail");
        }
    }
    output.push_str(
        "\n## Revisit conditions\n\n| Improvement | Condition or rationale |\n| --- | --- |\n",
    );
    for (path, decision) in records.iter().filter(|(_, decision)| {
        matches!(decision.status, Status::Declined | Status::OnHold)
            && (topic.is_none() || decision.topic.as_deref() == topic)
    }) {
        if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
            let title = cell(&decision.title).replace(']', "\\]");
            let condition = decision.revisit_when.as_deref().unwrap_or(&decision.reason);
            writeln!(
                output,
                "| [{title}]({decision_prefix}{name}) | {} |",
                cell(condition)
            )
            .expect("writing to String cannot fail");
        }
    }
    output
}

pub fn run(root: &Path, write: bool) -> io::Result<()> {
    let directory = root.join("docs/experiments/decisions");
    let index_path = directory.join("README.md");
    let existing = fs::read_to_string(&index_path)?;
    let (intro, _) = existing.split_once(TABLE_MARKER).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "Missing decision table marker in README.md",
        )
    })?;
    let records = load(&directory)?;
    let experiments = root.join("docs/experiments");
    let mut topics = Vec::new();
    for entry in fs::read_dir(&experiments)? {
        let entry = entry?;
        let Some(name) = entry.file_name().into_string().ok() else {
            continue;
        };
        if entry.file_type()?.is_dir()
            && !matches!(name.as_str(), "decisions" | "improvements")
            && entry.path().join("README.md").is_file()
        {
            topics.push(name);
        }
    }
    topics.sort();
    for (path, decision) in &records {
        if let Some(topic) = &decision.topic
            && !topics.contains(topic)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Unknown topic '{topic}' in {}", path.display()),
            ));
        }
    }
    let index = render(intro, &records, None);
    if write {
        for topic in topics {
            let path = experiments.join(&topic).join("README.md");
            let existing = fs::read_to_string(&path)?;
            let (intro, had_table) = match existing.split_once(TOPIC_TABLE_MARKER) {
                Some((intro, _)) => (intro.to_owned(), true),
                None => (format!("{}\n\n", existing.trim_end()), false),
            };
            if had_table
                || records
                    .iter()
                    .any(|(_, decision)| decision.topic.as_deref() == Some(&topic))
            {
                fs::write(path, render(&intro, &records, Some(&topic)))?;
            }
        }
        fs::write(index_path, index)
    } else {
        io::stdout().lock().write_all(index.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_global_and_filtered_topic_tables_from_records() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let experiments = root.path().join("docs/experiments");
        let decisions = experiments.join("decisions");
        let cli = experiments.join("cli");
        let worker = experiments.join("worker");
        for dir in [&decisions, &cli, &worker] {
            fs::create_dir_all(dir)?;
        }
        let global_index = decisions.join("README.md");
        let cli_index = cli.join("README.md");
        let worker_index = worker.join("README.md");
        fs::write(&global_index, format!("# Global\n\n{TABLE_MARKER}\n"))?;
        fs::write(&cli_index, "# CLI\n\n## Records\n")?;
        fs::write(&worker_index, "# Worker\n")?;
        fs::write(
            decisions.join("first.md"),
            r#"+++
date = "2026-12-12"
area = "CLI"
topic = "cli"
kind = "performance"
title = "Try a faster startup"
status = "Declined"
experiment = "Compare startup"
result = "Within baseline spread"
reason = "No observed effect"
revisit_when = "A new workload is available"
details = "[Evidence](../cli/record.md)"
[evidence]
baseline = "a1234567"
candidate = "b1234567"
samples = "20 pairs"
aa_spread = "2 ms"
+++
"#,
        )?;
        fs::write(
            decisions.join("legacy.md"),
            r#"+++
date = "2026-12-11"
area = "Server"
title = "Older decision"
status = "Adopted"
experiment = "Inspect behavior"
result = "Observed"
reason = "Keep behavior"
+++
"#,
        )?;

        run(root.path(), true)?;
        let global = fs::read_to_string(&global_index)?;
        let cli = fs::read_to_string(&cli_index)?;
        assert!(global.contains("[Older decision](./legacy.md)"));
        assert!(global.contains("[Evidence](../cli/record.md)"));
        assert!(cli.starts_with("# CLI\n\n## Records\n"));
        assert!(cli.contains("Performance | [Try a faster startup](../decisions/first.md)"));
        assert!(cli.contains("Samples: 20 pairs<br>A/A spread: 2 ms"));
        assert!(cli.contains("| A new workload is available |"));
        assert!(!cli.contains("Older decision"));
        assert_eq!(fs::read_to_string(&worker_index)?, "# Worker\n");

        run(root.path(), true)?;
        assert_eq!(fs::read_to_string(&cli_index)?, cli);
        assert_eq!(fs::read_to_string(&global_index)?, global);
        Ok(())
    }
}
