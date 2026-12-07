//! Render the release index from the individual improvement decisions.

use serde::Deserialize;
use std::fmt::Write as _;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

const TABLE_MARKER: &str = "<!-- Generated decision table -->";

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

fn render(intro: &str, records: &[(PathBuf, Decision)]) -> String {
    let mut output = format!("{intro}{TABLE_MARKER}\n");
    for (status, heading) in SECTIONS {
        write!(
            output,
            "\n## {heading}\n\n| Date | Area | Improvement | Experiment and conditions | Result | Rationale or revisit condition | Details |\n| --- | --- | --- | --- | --- | --- | --- |\n"
        )
        .expect("writing to String cannot fail");
        for (path, decision) in records
            .iter()
            .filter(|(_, decision)| decision.status == status)
        {
            let name = path
                .file_name()
                .expect("decision has a file name")
                .to_string_lossy();
            let title = cell(&decision.title).replace(']', "\\]");
            writeln!(
                output,
                "| {} | {} | [{}](./{}) | {} | {} | {} | {} |",
                cell(&decision.date),
                cell(&decision.area),
                title,
                name,
                cell(&decision.experiment),
                cell(&decision.result),
                cell(&decision.reason),
                cell(decision.details.as_deref().unwrap_or("—")),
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
    let index = render(intro, &load(&directory)?);
    if write {
        fs::write(index_path, index)
    } else {
        io::stdout().lock().write_all(index.as_bytes())
    }
}
