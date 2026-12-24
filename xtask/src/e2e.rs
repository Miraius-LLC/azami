use std::{
    io::{self, Write as _},
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
    time::Instant,
};

use serde::Deserialize;

const USAGE: &str = "cargo xtask e2e [family[/verb] | --list] [--azami PATH] [--ledger sqlite|postgres] [--agents substitute|real]";

pub fn run(args: impl Iterator<Item = String>) -> ExitCode {
    match Options::parse(args).and_then(|options| check(&options)) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("Could not run end-to-end checks: {error}");
            ExitCode::FAILURE
        }
    }
}

struct Options {
    selector: Option<String>,
    azami: Option<PathBuf>,
    ledger: String,
    agents: String,
}

impl Options {
    fn parse(mut args: impl Iterator<Item = String>) -> io::Result<Self> {
        let mut options = Self {
            selector: None,
            azami: None,
            ledger: "sqlite".into(),
            agents: "substitute".into(),
        };
        let invalid = || io::Error::other(USAGE);
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--azami" => options.azami = Some(PathBuf::from(args.next().ok_or_else(invalid)?)),
                "--ledger" => {
                    options.ledger = args
                        .next()
                        .filter(|value| matches!(value.as_str(), "sqlite" | "postgres"))
                        .ok_or_else(invalid)?;
                }
                "--agents" => {
                    options.agents = args
                        .next()
                        .filter(|value| matches!(value.as_str(), "substitute" | "real"))
                        .ok_or_else(invalid)?;
                }
                value
                    if options.selector.is_none()
                        && (value == "--list" || value == "--help" || valid_selector(value)) =>
                {
                    options.selector = Some(arg);
                }
                _ => return Err(invalid()),
            }
        }
        Ok(options)
    }
}

#[derive(Deserialize)]
struct Metadata {
    target_directory: PathBuf,
    packages: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    name: String,
    manifest_path: PathBuf,
    targets: Vec<Target>,
}

#[derive(Deserialize)]
struct Target {
    name: String,
    kind: Vec<String>,
}

enum Suite {
    Plain(PathBuf),
    Plugin(String),
}

impl Suite {
    fn command(&self, azami: &Path, selection: &str, options: &Options) -> Command {
        let mut command = match self {
            Self::Plain(executable) => Command::new(executable),
            Self::Plugin(package) => {
                let mut cargo = cargo();
                cargo.args([
                    "run",
                    "--quiet",
                    "--locked",
                    "-p",
                    package,
                    "--example",
                    "e2e",
                    "--",
                ]);
                cargo
            }
        };
        command
            .arg(azami)
            .arg(selection)
            .env("AZAMI_E2E_LEDGER", &options.ledger)
            .env("AZAMI_E2E_AGENTS", &options.agents);
        command
    }

    fn label(&self) -> &str {
        match self {
            Self::Plain(_) => "ordinary terminals",
            Self::Plugin(package) => package,
        }
    }
}

fn cargo() -> Command {
    let mut command = Command::new("cargo");
    command.current_dir(super::workspace_root());
    command
}

fn check(options: &Options) -> io::Result<bool> {
    let started = Instant::now();
    let selector = options.selector.as_deref();
    if selector == Some("--help") {
        println!("{USAGE}");
        return Ok(true);
    }
    let metadata = cargo()
        .args(["metadata", "--locked", "--no-deps", "--format-version", "1"])
        .output()?;
    if !metadata.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&metadata.stderr).into_owned(),
        ));
    }
    let metadata: Metadata = serde_json::from_slice(&metadata.stdout)?;
    if !cargo()
        .args(["build", "--locked", "-p", "azami-e2e", "--bins"])
        .status()?
        .success()
    {
        return Ok(false);
    }
    let executable = |name: &str| {
        metadata
            .target_directory
            .join("debug")
            .join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
    };
    let azami = options
        .azami
        .as_ref()
        .map_or_else(|| Ok(executable("azami")), |path| path.canonicalize())?;
    let mut suites = vec![Suite::Plain(executable("azami-e2e"))];
    let plugins = super::workspace_root().join("plugins");
    suites.extend(
        metadata
            .packages
            .into_iter()
            .filter(|package| {
                package.manifest_path.starts_with(&plugins)
                    && package.targets.iter().any(|target| {
                        target.name == "e2e" && target.kind.iter().any(|kind| kind == "example")
                    })
            })
            .map(|package| Suite::Plugin(package.name)),
    );

    let mut selected = Vec::new();
    let mut discovery_failed = false;
    for suite in &suites {
        let output = suite
            .command(&azami, "--list", options)
            .stderr(Stdio::inherit())
            .output()?;
        if !output.status.success() {
            eprintln!("FAIL listing {}", suite.label());
            discovery_failed = true;
            continue;
        }
        let list = String::from_utf8(output.stdout).map_err(io::Error::other)?;
        for name in list.lines().map(str::trim).filter(|name| !name.is_empty()) {
            if !name.contains('/') || !valid_selector(name) {
                return Err(io::Error::other(format!(
                    "Invalid scenario label from {}: {name:?}",
                    suite.label()
                )));
            }
            if selector.is_none_or(|filter| filter == "--list" || matches_selector(name, filter)) {
                selected.push((suite, name.to_owned()));
            }
        }
    }
    if selected.is_empty() {
        eprintln!("No end-to-end scenarios matched.");
        return Ok(false);
    }
    if selector == Some("--list") {
        for (suite, name) in selected {
            println!("{name}\t{}", suite.label());
        }
        return Ok(!discovery_failed);
    }
    if options.azami.is_none()
        && !cargo()
            .args(["build", "--locked", "-p", "azami", "--bin", "azami"])
            .status()?
            .success()
    {
        return Ok(false);
    }
    let version = Command::new(&azami).arg("--version").output()?;
    if !version.status.success() {
        return Err(io::Error::other(
            "the selected azami executable failed --version",
        ));
    }
    let version = String::from_utf8(version.stdout).map_err(io::Error::other)?;
    let ledger = if options.ledger == "postgres" {
        "PostgreSQL 19"
    } else {
        "SQLite"
    };
    println!(
        "Azami: {} ({}) | Ledger: {ledger} | Agents: {}",
        version.trim(),
        azami.display(),
        options.agents
    );
    let (mut passed, mut failed, mut skipped) = (0, 0, 0);
    let running = Instant::now();
    for (suite, name) in selected {
        let context = format!(
            "{name} | {} | Agents: {} | Ledger: {ledger} | Host: {} | Platform: {}/{}",
            version.trim(),
            options.agents,
            suite.label(),
            std::env::consts::OS,
            std::env::consts::ARCH,
        );
        println!("RUN {context}");
        let scene = Instant::now();
        let output = suite.command(&azami, &name, options).output();
        let seconds = scene.elapsed().as_secs_f64();
        let (mut calls, mut healthy) = (0, 0);
        if let Ok(output) = &output {
            io::stdout().write_all(&output.stdout)?;
            io::stderr().write_all(&output.stderr)?;
            for line in String::from_utf8_lossy(&output.stdout).lines() {
                match line {
                    "CHECK team_alive BEGIN" => calls += 1,
                    "CHECK team_alive PASS" => healthy += 1,
                    _ => {}
                }
            }
        }
        let checks = format!("team_alive {healthy}/{calls}");
        match output {
            Ok(output) if output.status.success() && calls > 0 && calls == healthy => {
                println!("PASS {context} | {seconds:.3} s | {checks}");
                passed += 1;
            }
            Ok(output) if output.status.code() == Some(77) => {
                println!("SKIP {context} | {seconds:.3} s | {checks}");
                skipped += 1;
            }
            outcome => {
                eprintln!("FAIL {context} | {seconds:.3} s | {checks}");
                if let Ok(output) = outcome {
                    let log = tempfile::Builder::new()
                        .prefix("azami-e2e-failed-")
                        .suffix(".log")
                        .tempfile();
                    let saved = log.and_then(|mut log| {
                        writeln!(log, "{context}\nExit status: {}", output.status)?;
                        log.write_all(&output.stdout)?;
                        log.write_all(&output.stderr)?;
                        log.keep()
                            .map(|(_, path)| path)
                            .map_err(|error| error.error)
                    });
                    match saved {
                        Ok(path) => eprintln!("  Log: {}", path.display()),
                        Err(error) => eprintln!("  Could not preserve the scene log: {error}"),
                    }
                } else if let Err(error) = outcome {
                    eprintln!("  Could not start the scene: {error}");
                }
                let path = options.azami.as_ref().map_or_else(String::new, |_| {
                    format!(
                        " --azami '{}'",
                        azami.display().to_string().replace('\'', "'\\''")
                    )
                });
                eprintln!(
                    "  cargo xtask e2e {name}{path} --ledger {} --agents {}",
                    options.ledger, options.agents
                );
                failed += 1;
            }
        }
    }
    println!(
        "{passed} passed, {failed} failed, {skipped} skipped | scenes {:.3} s | total {:.3} s.",
        running.elapsed().as_secs_f64(),
        started.elapsed().as_secs_f64()
    );
    Ok(passed != 0 && failed == 0 && !discovery_failed)
}

fn valid_selector(value: &str) -> bool {
    let part = |value: &str| {
        !value.is_empty() && value.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
    };
    value
        .split_once('/')
        .map_or_else(|| part(value), |(family, verb)| part(family) && part(verb))
}

fn matches_selector(name: &str, selector: &str) -> bool {
    name == selector
        || name
            .split_once('/')
            .is_some_and(|(family, _)| family == selector)
}
