use super::{Process, output, scratch};
use crate::experiments::{Result, file_digest, invalid};
use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

const BASE: &str = "dfd883285";
const CANDIDATE: &str = "e8d06a0ce";
const SOURCE: &str = "apps/azami/src/managed_worker.rs";

fn section<'a>(text: &'a str, start: &str, end: &str) -> Result<&'a str> {
    let start = text
        .find(start)
        .ok_or_else(|| invalid(format!("missing source marker {start}")))?;
    let end = text[start..]
        .find(end)
        .ok_or_else(|| invalid(format!("missing source marker {end}")))?;
    Ok(&text[start..start + end])
}

fn prepare(repo: &Path, scratch: &Path) -> Result<()> {
    let source = |revision| {
        output(
            Command::new("git")
                .arg("-C")
                .arg(repo)
                .args(["show", &format!("{revision}:{SOURCE}")]),
            10,
        )
    };
    let a = source(BASE)?;
    let b = source(CANDIDATE)?;
    let constants = b.lines().filter(|line| {
        line.strip_prefix("const ")
            .and_then(|tail| tail.split(':').next())
            .is_some_and(|name| {
                [
                    "CHILD_PROTOCOL",
                    "LEGACY_CHILD_VERSION",
                    "LATE_RECEIPT_CHILD_VERSION",
                    "CONTINUATION_CHILD_VERSION",
                    "ADAPTER_STATUS_CHILD_VERSION",
                    "CHILD_VERSION",
                    "OWNED_RECEIPT_CHILD_VERSION",
                    "PROBE",
                ]
                .contains(&name)
            })
    });
    let pin = |text: &str, name: &str, copy: &str| -> Result<String> {
        Ok(section(text,"async fn pin_image(","async fn probe_child_version(")?
            .replace("fn pin_image(", &format!("fn pin_{name}("))
            .replacen(copy,&format!("    let copy_start = Instant::now();\n{copy}"),1)
            .replacen("    std::fs::set_permissions","    let copy_ns = copy_start.elapsed().as_nanos();\n    std::fs::set_permissions",1)
            .replacen("        protocol_version,","        protocol_version,\n        copy_ns,",1))
    };
    let pins = [
        pin(&a, "a", "    std::fs::copy")?,
        pin(&b, "b", "    #[cfg(target_os")?,
    ];
    let program = std::iter::once(PROGRAM)
        .chain(constants)
        .chain(std::iter::once(section(
            &b,
            "pub(crate) fn fingerprint(",
            "fn nonce(",
        )?))
        .chain(pins.iter().map(String::as_str))
        .chain(std::iter::once(section(
            &b,
            "async fn probe_child_version(",
            "fn host_child_link(",
        )?))
        .collect::<Vec<_>>()
        .join("\n");
    fs::create_dir_all(scratch.join("src"))?;
    fs::write(scratch.join("Cargo.toml"), MANIFEST)?;
    fs::write(scratch.join("src/main.rs"), program)?;
    Ok(())
}

fn resident(pid: u32, page_size: u64) -> u64 {
    fs::read_to_string(format!("/proc/{pid}/statm"))
        .ok()
        .and_then(|row| row.split_whitespace().nth(1)?.parse::<u64>().ok())
        .map_or(0, |pages| pages * page_size / 1024)
}

fn measure(binary: &Path, arguments: [&str; 4], page_size: u64) -> Result<[u64; 6]> {
    let temporary = scratch("/tmp", "azami-pin-")?;
    let usage = temporary.path().join("usage");
    let child_pid = temporary.path().join("pid");
    let result = temporary.path().join("stdout");
    let mut process = Process::start(
        Command::new("/usr/bin/time")
            .args(["-f", "%M", "-o"])
            .arg(&usage)
            .args([
                "/bin/sh",
                "-c",
                "printf '%s\\n' \"$$\" > \"$1\"; shift; exec \"$@\"",
                "pin-trial",
            ])
            .arg(&child_pid)
            .arg(binary)
            .args(arguments)
            .stdout(fs::File::create(&result)?)
            .stdin(Stdio::null()),
    )?;
    let (mut peak_group, mut peak_child) = (0, 0);
    let status = loop {
        if let Some(status) = process.0.try_wait()? {
            break status;
        }
        if let Ok(pid) = fs::read_to_string(&child_pid)
            && let Ok(pid) = pid.trim().parse::<u32>()
        {
            let children =
                fs::read_to_string(format!("/proc/{pid}/task/{pid}/children")).unwrap_or_default();
            let children = children
                .split_whitespace()
                .filter_map(|child| child.parse().ok())
                .map(|child| resident(child, page_size))
                .sum();
            peak_child = peak_child.max(children);
            peak_group = peak_group.max(children + resident(pid, page_size));
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    let result = fs::read_to_string(result)?;
    if !status.success() {
        return Err(invalid(format!(
            "{} exited {status}: {result}",
            arguments[0]
        )));
    }
    let fields = result
        .split_whitespace()
        .map(integer)
        .collect::<Result<Vec<_>>>()?;
    let [elapsed, copy, protocol] = fields.as_slice() else {
        return Err(invalid("invalid pin probe output"));
    };
    Ok([
        *elapsed,
        *copy,
        *protocol,
        integer(fs::read_to_string(usage)?.trim())?,
        peak_group,
        peak_child,
    ])
}

fn integer(value: &str) -> Result<u64> {
    value
        .parse()
        .map_err(|_| invalid(format!("invalid pin sample: {value}")))
}

pub(super) fn run(phase: &str, repo: &str, scratch: &str, image: &str) -> Result<()> {
    let scratch = Path::new(scratch);
    match phase {
        "prepare" => prepare(repo.as_ref(), scratch),
        "measure" if cfg!(target_os = "linux") => {
            let image_digest = file_digest(image.as_ref())?.1;
            let binary = scratch.join("target/release/pin");
            let scratch_text = scratch
                .to_str()
                .ok_or_else(|| invalid("scratch path must be UTF-8"))?;
            let page_size = integer(output(Command::new("getconf").arg("PAGESIZE"), 5)?.trim())?;
            let probe = |variant| {
                measure(
                    &binary,
                    [variant, image, scratch_text, &image_digest],
                    page_size,
                )
            };
            for variant in ["a", "b", "a", "b"] {
                probe(variant)?;
            }
            println!(
                "cohort,pair,position,variant,pin_ns,copy_ns,protocol,wait4_peak_kib,sampled_group_peak_kib,sampled_children_peak_kib"
            );
            let mut protocol = None;
            for (cohort, pairs) in [("aa", 20), ("ab", 40)] {
                for pair in 1..=pairs {
                    let order = if cohort == "aa" {
                        ["a", "a"]
                    } else if pair % 2 == 1 {
                        ["a", "b"]
                    } else {
                        ["b", "a"]
                    };
                    for (position, variant) in order.into_iter().enumerate() {
                        let row = probe(variant)?;
                        if *protocol.get_or_insert(row[2]) != row[2] {
                            return Err(invalid("protocol output differed"));
                        }
                        println!(
                            "{cohort},{pair},{},{variant},{},{},{},{},{},{}",
                            position + 1,
                            row[0],
                            row[1],
                            row[2],
                            row[3],
                            row[4],
                            row[5]
                        );
                    }
                }
            }
            Ok(())
        }
        _ => Err(invalid("use prepare, or run measure on Linux")),
    }
}

const PROGRAM: &str = r#"
use std::{io::{self, Read as _}, os::unix::fs::PermissionsExt as _, path::{Path, PathBuf}, process::Stdio, time::{Duration, Instant}};
use tokio::{io::AsyncReadExt as _, process::Command, time::timeout};
use sha2::{Sha256, Digest as _};

#[derive(Debug)]
enum Error { Io(io::Error), Protocol, Timeout, TargetChanged, ChildProtocolMismatch }
impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self { Self::Io(error) }
}
struct HostPlan { executable: PathBuf, state: PathBuf }
struct PinnedImage { protocol_version: u32, directory: tempfile::TempDir, executable: PathBuf, copy_ns: u128 }

#[tokio::main(flavor = "multi_thread")]
async fn main() -> Result<(), Error> {
    let mut args = std::env::args_os().skip(1);
    let variant = args.next().unwrap();
    let plan = HostPlan { executable: args.next().unwrap().into(), state: args.next().unwrap().into() };
    let selection = args.next().unwrap().into_string().unwrap();
    let start = Instant::now();
    let image = if variant == "a" { pin_a(&plan, &selection).await? } else { pin_b(&plan, &selection).await? };
    let elapsed = start.elapsed().as_nanos();
    assert!(image.executable.starts_with(image.directory.path()));
    println!("{elapsed}\t{}\t{}", image.copy_ns, image.protocol_version);
    Ok(())
}
"#;

const MANIFEST: &str = r#"
[package]
name = "pin"
version = "0.0.0"
edition = "2024"

[dependencies]
sha2 = "=0.11.3"
tempfile = "=3.27.0"
tokio = { version = "=1.54.2", features = ["rt-multi-thread", "macros", "io-util", "process", "time"] }
"#;
