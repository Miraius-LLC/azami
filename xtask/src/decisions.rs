//! Render the performance trial indexes from the records' front matter.

use serde::Deserialize;
use std::fmt::Write as _;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

const TABLE_MARKER: &str = "<!-- Generated decision table -->";
const TOPIC_TABLE_MARKER: &str = "<!-- Generated topic decisions -->";
const COLUMNS: &str = "| Date | Category | Title | Decision | Reason | Details |\n\
                      | --- | --- | --- | --- | --- | --- |\n";

#[derive(Deserialize)]
struct Trial {
    date: String,
    topic: String,
    title: String,
    status: Status,
    reason: String,
    trial_kind: Kind,
    revisit_when: Option<String>,
    anchor: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Kind {
    Latency,
    Instructions,
    Cpu,
    Wall,
    Memory,
    Io,
    Size,
    CiTime,
    Diagnosis,
}

impl Kind {
    fn label(&self) -> &'static str {
        match self {
            Self::Latency => "Latency",
            Self::Instructions => "Instructions",
            Self::Cpu => "CPU",
            Self::Wall => "Wall",
            Self::Memory => "Memory",
            Self::Io => "I/O",
            Self::Size => "Size",
            Self::CiTime => "CI time",
            Self::Diagnosis => "Diagnosis",
        }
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
    Stopped,
    Unmeasurable,
    Unverified,
}

const SECTIONS: [(Status, &str); 7] = [
    (Status::Adopted, "Adopted"),
    (Status::Declined, "Declined"),
    (Status::OnHold, "On hold"),
    (Status::InProgress, "In progress"),
    (Status::Stopped, "Stopped"),
    (Status::Unmeasurable, "Unmeasurable"),
    (Status::Unverified, "Unverified"),
];

fn invalid(path: &Path, message: impl std::fmt::Display) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("{}: {message}", path.display()),
    )
}

fn read_trials(path: &Path) -> io::Result<Vec<Trial>> {
    let content = fs::read_to_string(path)?;
    let mut lines = content.lines();
    if lines.next() != Some("+++") {
        return Ok(Vec::new());
    }

    let mut header = String::new();
    for line in &mut lines {
        if line == "+++" {
            let mut table: toml::Table =
                toml::from_str(&header).map_err(|error| invalid(path, error))?;
            let single = table.contains_key("trial_kind");
            let trials: Vec<Trial> = match (single, table.remove("trials")) {
                (true, Some(_)) => {
                    return Err(invalid(path, "use either a single trial or [[trials]]"));
                }
                (true, None) => vec![table.try_into().map_err(|error| invalid(path, error))?],
                (false, Some(trials)) => trials.try_into().map_err(|error| invalid(path, error))?,
                (false, None) => Vec::new(),
            };
            for trial in &trials {
                if let Some(anchor) = &trial.anchor
                    && (anchor.is_empty()
                        || !anchor.bytes().all(|byte| {
                            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'
                        }))
                {
                    return Err(invalid(path, format!("invalid trial anchor '{anchor}'")));
                }
            }
            return Ok(trials);
        }
        writeln!(header, "{line}").expect("writing to String cannot fail");
    }
    Err(invalid(path, "missing closing +++"))
}

fn collect_trials(
    experiments: &Path,
    directory: &Path,
    topics: &[String],
    records: &mut Vec<(PathBuf, Trial)>,
) -> io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            collect_trials(experiments, &path, topics, records)?;
        } else if file_type.is_file()
            && path.extension().is_some_and(|extension| extension == "md")
            && entry.file_name() != "README.md"
        {
            let relative = path
                .strip_prefix(experiments)
                .expect("scanning experiment directories");
            let area = relative
                .iter()
                .next()
                .expect("record has an area directory");
            for trial in read_trials(&path)? {
                if !topics.contains(&trial.topic) {
                    return Err(invalid(&path, format!("unknown topic '{}'", trial.topic)));
                }
                if area != "decisions" && area != trial.topic.as_str() {
                    return Err(invalid(
                        &path,
                        format!("topic '{}' differs from the record directory", trial.topic),
                    ));
                }
                records.push((relative.to_path_buf(), trial));
            }
        }
    }
    Ok(())
}

fn cell(value: &str) -> String {
    value
        .replace('|', "&#124;")
        .lines()
        .collect::<Vec<_>>()
        .join("<br>")
}

fn record_link(path: &Path, anchor: Option<&str>) -> String {
    let relative = path
        .iter()
        .map(|part| part.to_string_lossy())
        .collect::<Vec<_>>()
        .join("/");
    let fragment = anchor.map_or_else(String::new, |anchor| format!("#{anchor}"));
    format!("[Record](../{relative}{fragment})")
}

fn render(intro: &str, records: &[(PathBuf, Trial)], topic: Option<&str>) -> String {
    let marker = if topic.is_some() {
        TOPIC_TABLE_MARKER
    } else {
        TABLE_MARKER
    };
    let mut output = format!("{intro}{marker}\n");
    let selected = || {
        records
            .iter()
            .filter(|(_, trial)| topic.is_none_or(|area| area == trial.topic))
    };
    for (status, heading) in SECTIONS {
        let mut rows = selected()
            .filter(|(_, trial)| trial.status == status)
            .peekable();
        if rows.peek().is_none() {
            if topic.is_none() {
                writeln!(output, "\n## {heading}\n\nNo recorded trials.")
                    .expect("writing to String cannot fail");
            }
            continue;
        }
        write!(output, "\n## {heading}\n\n{COLUMNS}").expect("writing to String cannot fail");
        for (path, trial) in rows {
            let category = if topic.is_some() {
                trial.trial_kind.label()
            } else {
                &trial.topic
            };
            writeln!(
                output,
                "| {} | {} | {} | {heading} | {} | {} |",
                cell(&trial.date),
                cell(category),
                cell(&trial.title),
                cell(&trial.reason),
                record_link(path, trial.anchor.as_deref()),
            )
            .expect("writing to String cannot fail");
        }
    }

    let mut revisitable = selected()
        .filter(|(_, trial)| {
            matches!(
                trial.status,
                Status::Declined | Status::OnHold | Status::Stopped
            )
        })
        .peekable();
    if revisitable.peek().is_some() {
        output.push_str("\n## Revisit conditions\n\n");
    } else if topic.is_some() && selected().next().is_none() {
        output.push_str("\nNo rows generated from trial front matter in this area. See the record list above for earlier measurements.\n");
    }
    for (path, trial) in revisitable {
        let condition = trial.revisit_when.as_deref().unwrap_or("Not recorded");
        writeln!(
            output,
            "- **{}** — {} ({})",
            cell(&trial.title),
            cell(condition),
            record_link(path, trial.anchor.as_deref())
        )
        .expect("writing to String cannot fail");
    }
    output
}

pub fn run(root: &Path, write: bool) -> io::Result<()> {
    let experiments = root.join("docs/experiments");
    let index_path = experiments.join("improvements/README.md");
    let existing = fs::read_to_string(&index_path)?;
    let (intro, _) = existing
        .split_once(TABLE_MARKER)
        .ok_or_else(|| invalid(&index_path, "missing decision table marker"))?;

    let mut topics = Vec::new();
    for entry in fs::read_dir(&experiments)? {
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else {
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
    let mut records = Vec::new();
    for name in topics.iter().map(String::as_str).chain(["decisions"]) {
        collect_trials(&experiments, &experiments.join(name), &topics, &mut records)?;
    }
    records.sort_by(|(path_a, a), (path_b, b)| {
        (a.date == "Unknown")
            .cmp(&(b.date == "Unknown"))
            .then_with(|| b.date.cmp(&a.date))
            .then_with(|| path_a.cmp(path_b))
    });

    let index = render(intro, &records, None);
    if !write {
        return io::stdout().lock().write_all(index.as_bytes());
    }

    for topic in topics {
        let path = experiments.join(&topic).join("README.md");
        let existing = fs::read_to_string(&path)?;
        let intro = match existing.split_once(TOPIC_TABLE_MARKER) {
            Some((intro, _)) => intro.to_owned(),
            None => format!("{}\n\n", existing.trim_end()),
        };
        fs::write(path, render(&intro, &records, Some(&topic)))?;
    }
    fs::write(index_path, index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_both_indexes_from_performance_records_only() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let experiments = root.path().join("docs/experiments");
        let decisions = experiments.join("decisions");
        let improvements = experiments.join("improvements");
        let cli = experiments.join("cli");
        let worker = experiments.join("worker");
        for dir in [&decisions, &improvements, &cli, &worker] {
            fs::create_dir_all(dir)?;
        }
        let central_index = improvements.join("README.md");
        let cli_index = cli.join("README.md");
        let worker_index = worker.join("README.md");
        fs::write(&central_index, format!("# Index\n\n{TABLE_MARKER}\n"))?;
        fs::write(&cli_index, "# CLI\n\n## Records\n")?;
        fs::write(&worker_index, "# Worker\n")?;
        fs::write(
            decisions.join("legacy.md"),
            "+++\nkind = \"operations\"\n+++\n",
        )?;
        fs::create_dir(cli.join("startup"))?;
        for (index, (state, status)) in SECTIONS.iter().enumerate() {
            let revisit = if *state == Status::Stopped {
                ""
            } else {
                "revisit_when = \"A representative fixture is available\"\n"
            };
            let record = if index == 0 {
                cli.join("startup/trial.md")
            } else {
                decisions.join(format!("trial-{index}.md"))
            };
            fs::write(
                record,
                format!(
                    r#"+++
date = "2026-12-12"
topic = "cli"
trial_kind = "latency"
title = "Startup | {index}"
status = "{status}"
reason = "Observed"
{revisit}+++
"#
                ),
            )?;
        }

        run(root.path(), true)?;
        let global = fs::read_to_string(&central_index)?;
        let area = fs::read_to_string(&cli_index)?;
        assert!(global.contains(COLUMNS));
        assert!(global.contains(
            "| cli | Startup &#124; 0 | Adopted | Observed | [Record](../cli/startup/trial.md) |"
        ));
        assert!(area.starts_with("# CLI\n\n## Records\n"));
        assert!(area.contains("| Latency | Startup &#124; 1 | Declined | Observed | [Record](../decisions/trial-1.md) |"));
        for (_, status) in SECTIONS {
            assert!(global.contains(&format!("| {status} | Observed |")));
        }
        assert!(global.contains("**Startup &#124; 1** — A representative fixture is available"));
        assert!(global.contains("**Startup &#124; 4** — Not recorded"));
        assert!(!global.contains("legacy.md"));
        assert!(!fs::read_to_string(&worker_index)?.contains("Startup"));

        run(root.path(), true)?;
        assert_eq!(fs::read_to_string(&cli_index)?, area);
        assert_eq!(fs::read_to_string(&central_index)?, global);
        Ok(())
    }

    #[test]
    fn reports_invalid_trial_metadata() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let record = root.path().join("trial.md");
        fs::write(&record, "+++\ntrial_kind = \"correctness\"\n+++\n")?;
        let error = read_trials(&record)
            .err()
            .expect("invalid performance front matter");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(error.to_string().contains("trial.md"));
        Ok(())
    }

    #[test]
    fn rejects_mixed_single_and_multiple_trial_forms() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let record = root.path().join("mixed.md");
        fs::write(
            &record,
            "+++\ntrial_kind = \"latency\"\n[[trials]]\ntrial_kind = \"wall\"\n+++\n",
        )?;
        let error = read_trials(&record).err().expect("mixed trial metadata");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(
            error
                .to_string()
                .contains("either a single trial or [[trials]]")
        );
        Ok(())
    }

    #[test]
    fn renders_each_trial_in_a_shared_file_in_its_own_section() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let record = root.path().join("shared.md");
        let rows = [
            ("Declined", "comparison"),
            ("Stopped", "warm-up"),
            ("Unmeasurable", "collector"),
        ];
        let mut metadata = String::from("+++\n");
        for (status, anchor) in rows {
            writeln!(
                metadata,
                r#"[[trials]]
date = "2026-12-12"
topic = "cli"
title = "{anchor}"
status = "{status}"
reason = "Observed"
trial_kind = "latency"
anchor = "{anchor}"
revisit_when = "Use the same fixture."
"#
            )
            .expect("writing to String cannot fail");
        }
        metadata.push_str("+++\n");
        fs::write(&record, metadata)?;
        let records: Vec<_> = read_trials(&record)?
            .into_iter()
            .map(|trial| (PathBuf::from("cli/shared.md"), trial))
            .collect();
        assert_eq!(records.len(), rows.len());
        let central = render("# Index\n\n", &records, None);
        let cli = render("# CLI\n\n", &records, Some("cli"));
        for (status, anchor) in rows {
            assert!(central.contains(&format!(
                "| cli | {anchor} | {status} | Observed | [Record](../cli/shared.md#{anchor}) |"
            )));
            assert!(cli.contains(&format!(
                "| Latency | {anchor} | {status} | Observed | [Record](../cli/shared.md#{anchor}) |"
            )));
        }
        assert!(!render("", &records, Some("worker")).contains("shared.md"));
        Ok(())
    }
}
