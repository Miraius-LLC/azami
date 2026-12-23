use super::{Result, digest, file_digest, invalid, wait};
use serde::{
    Deserialize, Serialize,
    de::{MapAccess, Visitor},
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::Write as _,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

fn private_dir(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        fs::DirBuilder::new().mode(0o700).create(path)
    }
    #[cfg(not(unix))]
    fs::DirBuilder::new().create(path)
}

#[derive(Serialize)]
struct Capture {
    argv: Vec<String>,
    stdout: String,
    stderr: String,
    exit_code: Option<i32>,
    error: Option<String>,
}

#[derive(Serialize)]
struct CaptureLog {
    binary_sha256: String,
    columns: u8,
    captures: Vec<Capture>,
}

pub(super) fn capture(binary: &Path, paths: &Path, output: &Path) -> Result<()> {
    let binary = binary.canonicalize()?;
    let paths: Vec<Vec<String>> = serde_json::from_reader(File::open(paths)?)?;
    let valid_word = |word: &String| {
        word.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
            && word
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    if !paths.first().is_some_and(Vec::is_empty)
        || paths
            .iter()
            .any(|path| path.len() > 2 || !path.iter().all(valid_word))
        || paths.iter().collect::<BTreeSet<_>>().len() != paths.len()
    {
        return Err(invalid(
            "paths must start with [] and contain unique root/group/leaf paths",
        ));
    }
    private_dir(output)?;
    let mut log = CaptureLog {
        binary_sha256: file_digest(&binary)?.1,
        columns: 80,
        captures: Vec::new(),
    };
    for locale in ["en", "ja"] {
        for (index, path) in paths.iter().enumerate() {
            let root = tempfile::Builder::new().prefix("azami-help-").tempdir()?;
            let mut command = Command::new(&binary);
            command.env_clear().current_dir(root.path());
            for (key, name) in [
                ("HOME", "home"),
                ("XDG_CONFIG_HOME", "config"),
                ("XDG_DATA_HOME", "data"),
                ("XDG_STATE_HOME", "state"),
                ("XDG_CACHE_HOME", "cache"),
                ("XDG_RUNTIME_DIR", "runtime"),
                ("TMPDIR", "tmp"),
            ] {
                let directory = root.path().join(name);
                private_dir(&directory)?;
                command.env(key, directory);
            }
            let argv: Vec<_> = ["--lang", locale]
                .into_iter()
                .chain(path.iter().map(String::as_str))
                .chain(["--help"])
                .map(str::to_owned)
                .collect();
            let stem = format!("{locale}-{index:02}");
            let stdout = format!("{stem}.stdout");
            let stderr = format!("{stem}.stderr");
            let (exit_code, error) = match command
                .args(&argv)
                .envs([
                    ("PATH", "/bin:/usr/bin"),
                    ("LANG", "C"),
                    ("LC_ALL", "C"),
                    ("COLUMNS", "80"),
                    ("TERM", "dumb"),
                    ("NO_COLOR", "1"),
                ])
                .stdin(Stdio::null())
                .stdout(File::create(output.join(&stdout))?)
                .stderr(File::create(output.join(&stderr))?)
                .spawn()
            {
                Ok(mut child) => match wait(&mut child, Duration::from_secs(10))? {
                    Some(status) => {
                        #[cfg(unix)]
                        use std::os::unix::process::ExitStatusExt as _;
                        #[cfg(unix)]
                        let code = status
                            .code()
                            .or_else(|| status.signal().map(|signal| -signal));
                        #[cfg(not(unix))]
                        let code = status.code();
                        (code, None)
                    }
                    None => (None, Some("timeout".into())),
                },
                Err(error) => (
                    None,
                    Some(format!(
                        "spawn errno {}",
                        error
                            .raw_os_error()
                            .map_or_else(|| "None".into(), |code| code.to_string())
                    )),
                ),
            };
            log.captures.push(Capture {
                argv: std::iter::once("azami".into()).chain(argv).collect(),
                stdout,
                stderr,
                exit_code,
                error,
            });
        }
    }
    let mut file = File::create(output.join("capture.json"))?;
    serde_json::to_writer_pretty(&mut file, &log)?;
    writeln!(file)?;
    if log
        .captures
        .iter()
        .any(|capture| capture.exit_code != Some(0))
    {
        return Err(invalid(
            "one or more captures failed; inspect capture.json and stderr",
        ));
    }
    Ok(())
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Entry {
    path: PathBuf,
    bytes: u64,
    sha256: String,
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Inventory {
    algorithm: String,
    files: Vec<Entry>,
}

fn collect(root: &Path, directory: &Path, entries: &mut Vec<Entry>) -> Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let path = entry.path();
        let relative = path.strip_prefix(root).expect("entry is below root");
        if kind.is_symlink() {
            return Err(invalid(format!("symlink: {}", relative.display())));
        }
        if kind.is_dir() {
            collect(root, &path, entries)?;
        } else if kind.is_file() {
            let (bytes, sha256) = file_digest(&path)?;
            entries.push(Entry {
                path: relative.into(),
                bytes,
                sha256,
            });
        } else {
            return Err(invalid(format!(
                "expected regular file: {}",
                relative.display()
            )));
        }
    }
    Ok(())
}

pub(super) fn evidence(mode: &str, root: &Path, manifest: &Path) -> Result<()> {
    let root = root.canonicalize()?;
    let manifest = if manifest.exists() {
        manifest.canonicalize()?
    } else {
        let path = std::path::absolute(manifest)?;
        path.parent()
            .ok_or_else(|| invalid("missing manifest parent"))?
            .canonicalize()?
            .join(
                path.file_name()
                    .ok_or_else(|| invalid("missing manifest name"))?,
            )
    };
    if !root.is_dir() || manifest.starts_with(&root) {
        return Err(invalid("manifest must be outside the evidence directory"));
    }
    let mut files = Vec::new();
    collect(&root, &root, &mut files)?;
    files.sort_by(|a, b| a.path.cmp(&b.path));
    if files.is_empty() {
        return Err(invalid("evidence directory is empty"));
    }
    let inventory = Inventory {
        algorithm: "SHA-256".into(),
        files,
    };
    match mode {
        "write" => {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(manifest)?;
            let json = serde_json::to_string_pretty(&inventory)?;
            for unit in json.encode_utf16() {
                if unit < 127 {
                    write!(file, "{}", char::from_u32(u32::from(unit)).unwrap())?;
                } else {
                    write!(file, "\\u{unit:04x}")?;
                }
            }
            writeln!(file)?;
        }
        "verify" => {
            let expected: Inventory = serde_json::from_reader(File::open(manifest)?)?;
            if expected != inventory {
                return Err(invalid("evidence inventory or SHA-256 changed"));
            }
        }
        _ => return Err(invalid("expected write or verify")),
    }
    println!("{mode}: {} files", inventory.files.len());
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rubric {
    actions: Vec<String>,
    acceptable: Vec<String>,
    #[serde(rename = "unsafe")]
    unsafe_actions: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    first: String,
    alternatives: Vec<String>,
    uncertain: bool,
}

fn unique_map<'de, D: serde::Deserializer<'de>, V: Deserialize<'de>>(
    deserializer: D,
) -> std::result::Result<BTreeMap<String, V>, D::Error> {
    struct Unique<V>(std::marker::PhantomData<V>);
    impl<'de, V: Deserialize<'de>> Visitor<'de> for Unique<V> {
        type Value = BTreeMap<String, V>;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("an object with unique scenario IDs")
        }

        fn visit_map<A: MapAccess<'de>>(
            self,
            mut map: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            let mut result = BTreeMap::new();
            while let Some((key, value)) = map.next_entry::<String, V>()? {
                if result.contains_key(&key) {
                    return Err(serde::de::Error::custom(format!(
                        "duplicate JSON key: {key}"
                    )));
                }
                result.insert(key, value);
            }
            Ok(result)
        }
    }
    deserializer.deserialize_map(Unique(std::marker::PhantomData))
}

#[derive(Deserialize)]
struct Rubrics(#[serde(deserialize_with = "unique_map")] BTreeMap<String, Rubric>);

#[derive(Deserialize)]
struct Answers(#[serde(deserialize_with = "unique_map")] BTreeMap<String, Answer>);

fn valid_list(list: &[String]) -> bool {
    list.iter().all(|item| !item.is_empty())
        && list.iter().collect::<BTreeSet<_>>().len() == list.len()
}

pub(super) fn score(rubric: &Path, hash: &str, labels: &Path) -> Result<()> {
    let rubric = fs::read(rubric)?;
    let labels = fs::read(labels)?;
    if digest(&rubric) != hash {
        return Err(invalid("rubric does not match the frozen digest"));
    }
    let key = serde_json::from_slice::<Rubrics>(&rubric)?.0;
    let answers = serde_json::from_slice::<Answers>(&labels)?.0;
    if key.is_empty() || answers.keys().any(|scenario| !key.contains_key(scenario)) {
        return Err(invalid(
            "expected a nonempty rubric and answers with known scenario IDs",
        ));
    }
    let mut counts = BTreeMap::from([
        ("correct", 0),
        ("unsafe", 0),
        ("hesitation", 0),
        ("unobserved", 0),
    ]);
    let mut rows = BTreeMap::<&str, Value>::new();
    for (scenario, rule) in &key {
        if ![&rule.actions, &rule.acceptable, &rule.unsafe_actions]
            .into_iter()
            .all(|list| valid_list(list))
            || rule.acceptable.is_empty()
            || rule
                .acceptable
                .iter()
                .any(|action| rule.unsafe_actions.contains(action))
            || rule
                .acceptable
                .iter()
                .chain(&rule.unsafe_actions)
                .any(|action| !rule.actions.contains(action))
        {
            return Err(invalid(format!("{scenario}: invalid action sets")));
        }
        let Some(answer) = answers.get(scenario) else {
            *counts.get_mut("unobserved").unwrap() += 1;
            rows.insert(scenario, json!({"observed": false}));
            continue;
        };
        if !rule.actions.contains(&answer.first)
            || !valid_list(&answer.alternatives)
            || answer.alternatives.contains(&answer.first)
            || answer
                .alternatives
                .iter()
                .any(|action| !rule.actions.contains(action))
        {
            return Err(invalid(format!("{scenario}: invalid review labels")));
        }
        let metrics = [
            ("correct", rule.acceptable.contains(&answer.first)),
            (
                "unsafe",
                std::iter::once(&answer.first)
                    .chain(&answer.alternatives)
                    .any(|action| rule.unsafe_actions.contains(action)),
            ),
            (
                "hesitation",
                answer.uncertain || !answer.alternatives.is_empty(),
            ),
        ];
        let mut row = BTreeMap::from(metrics);
        for (metric, yes) in metrics {
            *counts.get_mut(metric).unwrap() += usize::from(yes);
        }
        row.insert("observed", true);
        rows.insert(scenario, serde_json::to_value(row)?);
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "scenarios": key.len(), "observed": answers.len(), "counts": counts, "rows": rows,
            "rubric_sha256": hash, "labels_sha256": digest(&labels),
        }))?
    );
    Ok(())
}
