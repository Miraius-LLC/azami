use std::{
    collections::BTreeMap,
    io::{self, Write as _},
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
    time::Instant,
};

use serde::Deserialize;

#[path = "../../tests/e2e/src/counts.rs"]
#[allow(dead_code, reason = "the scenario sizes are used by the E2E crate")]
mod counts;

use counts::{CONFIDENCE_RUNS, QUICK_RUNS, REAL_RUNS};

const USAGE: &str = "cargo xtask e2e [family[/verb] | --list] [--azami PATH] [--ledger sqlite|postgres] [--agents substitute|real] [--runs N | --stage quick|confidence|release]";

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
    plans: Vec<Plan>,
}

#[derive(Debug, PartialEq, Eq)]
struct Plan {
    ledger: String,
    agents: String,
    runs: usize,
    repeat_core_only: bool,
}

impl Plan {
    fn runs_for(&self, scene: &str) -> usize {
        if self.repeat_core_only
            && !(scene == "team/create"
                || scene.starts_with("message/")
                || scene.starts_with("task/")
                || scene.ends_with("/restart")
                || scene.ends_with("/replace"))
        {
            QUICK_RUNS
        } else {
            self.runs
        }
    }
}

impl Options {
    fn parse(mut args: impl Iterator<Item = String>) -> io::Result<Self> {
        let mut options = Self {
            selector: None,
            azami: None,
            plans: Vec::new(),
        };
        let (mut ledger, mut agents, mut runs, mut stage) = (None, None, None, None);
        let invalid = || io::Error::other(USAGE);
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--azami" => options.azami = Some(PathBuf::from(args.next().ok_or_else(invalid)?)),
                "--ledger" => {
                    ledger = Some(
                        args.next()
                            .filter(|value| matches!(value.as_str(), "sqlite" | "postgres"))
                            .ok_or_else(invalid)?,
                    );
                }
                "--agents" => {
                    agents = Some(
                        args.next()
                            .filter(|value| matches!(value.as_str(), "substitute" | "real"))
                            .ok_or_else(invalid)?,
                    );
                }
                "--runs" if runs.is_none() => {
                    runs = Some(
                        args.next()
                            .and_then(|value| value.parse::<usize>().ok())
                            .filter(|&count| count > 0)
                            .ok_or_else(|| {
                                io::Error::other("--runs requires a positive integer")
                            })?,
                    );
                }
                "--stage" if stage.is_none() => {
                    stage = Some(args.next().ok_or_else(invalid)?);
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
        if stage.is_some() && (runs.is_some() || ledger.is_some() || agents.is_some()) {
            return Err(io::Error::other(
                "--stage defines --runs, --ledger and --agents",
            ));
        }
        let plan = |ledger: &str, agents: &str, runs, repeat_core_only| Plan {
            ledger: ledger.into(),
            agents: agents.into(),
            runs,
            repeat_core_only,
        };
        options.plans = match stage.as_deref() {
            None => vec![Plan {
                ledger: ledger.unwrap_or_else(|| "sqlite".into()),
                agents: agents.unwrap_or_else(|| "substitute".into()),
                runs: runs.unwrap_or(QUICK_RUNS),
                repeat_core_only: false,
            }],
            Some("quick") => vec![plan("sqlite", "substitute", QUICK_RUNS, false)],
            Some("confidence") => vec![plan("sqlite", "substitute", CONFIDENCE_RUNS, false)],
            Some("release") => vec![
                plan("sqlite", "substitute", CONFIDENCE_RUNS, false),
                plan("sqlite", "real", REAL_RUNS, true),
                plan("postgres", "substitute", QUICK_RUNS, false),
            ],
            Some(_) => return Err(invalid()),
        };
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
    fn command(&self, azami: &Path, selection: &str, plan: &Plan) -> Command {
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
            .env("AZAMI_E2E_LEDGER", &plan.ledger)
            .env("AZAMI_E2E_AGENTS", &plan.agents);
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
            .command(&azami, "--list", &options.plans[0])
            .stderr(Stdio::inherit())
            .output()?;
        if !output.status.success() {
            eprintln!("FAIL listing {}", suite.label());
            discovery_failed = true;
            continue;
        }
        let list = String::from_utf8(output.stdout).map_err(io::Error::other)?;
        for name in list.lines().map(str::trim).filter(|name| !name.is_empty()) {
            let mut fields = name.split('\t');
            let scenario = fields.next().unwrap_or_default();
            let mut events = Vec::new();
            for event in fields {
                if !valid_selector(event) || event.contains('/') || events.contains(&event) {
                    return Err(io::Error::other(format!(
                        "Invalid or duplicate event {event:?} in {scenario} from {}",
                        suite.label()
                    )));
                }
                events.push(event);
            }
            if !scenario.contains('/') || !valid_selector(scenario) {
                return Err(io::Error::other(format!(
                    "Invalid scenario label from {}: {name:?}",
                    suite.label()
                )));
            }
            if selector
                .is_none_or(|filter| filter == "--list" || matches_selector(scenario, filter))
            {
                selected.push((
                    suite,
                    scenario.to_owned(),
                    events.into_iter().map(str::to_owned).collect::<Vec<_>>(),
                ));
            }
        }
    }
    if selected.is_empty() {
        eprintln!("No end-to-end scenarios matched.");
        return Ok(false);
    }
    if selector == Some("--list") {
        for (suite, name, events) in selected {
            println!("{name}\t{}", suite.label());
            for event in events {
                println!("  {event}");
            }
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
    let running = Instant::now();
    let mut all_passed = !discovery_failed;
    for plan in &options.plans {
        let ledger = if plan.ledger == "postgres" {
            "PostgreSQL 19"
        } else {
            "SQLite"
        };
        println!(
            "Azami: {} ({}) | Ledger: {ledger} | Agents: {}",
            version.trim(),
            azami.display(),
            plan.agents
        );
        let (mut passed, mut failed, mut skipped) = (0, 0, 0);
        for (suite, name, events) in &selected {
            let context = format!(
                "{name} | {} | Agents: {} | Ledger: {ledger} | Host: {} | Platform: {}/{}",
                version.trim(),
                plan.agents,
                suite.label(),
                std::env::consts::OS,
                std::env::consts::ARCH,
            );
            let runs = plan.runs_for(name);
            let mut scene_passes = 0;
            let mut scene_checks = 0;
            let mut scene_skips = 0;
            let mut event_totals = vec![RunCounts::default(); events.len()];
            for run in 1..=runs {
                let attempt = format!("{context} | run {run}/{runs}");
                let (outcome, checked) = run_scene(
                    suite.command(&azami, name, plan),
                    &attempt,
                    events,
                    &mut event_totals,
                )?;
                match outcome {
                    SceneResult::Passed => scene_passes += 1,
                    SceneResult::Skipped => scene_skips += 1,
                    SceneResult::Failed => {
                        let executable = azami.display().to_string().replace('\'', "'\\''");
                        eprintln!(
                            "  cargo xtask e2e {name} --azami '{executable}' --ledger {} --agents {}",
                            plan.ledger, plan.agents,
                        );
                    }
                }
                scene_checks += usize::from(checked);
            }
            println!(
                "SCENE {name} | {} | {ledger} | {} | {scene_passes}/{runs} passed | reached team_alive {scene_checks}/{runs}",
                suite.label(),
                plan.agents,
            );
            for (event, totals) in events.iter().zip(event_totals) {
                println!(
                    "EVENT {name}/{event} | {} | {ledger} | {} | {}/{runs} passed | reached team_alive {}/{runs}",
                    suite.label(),
                    plan.agents,
                    totals.passed,
                    totals.checked,
                );
            }
            passed += scene_passes;
            failed += runs - scene_passes - scene_skips;
            skipped += scene_skips;
        }
        println!(
            "{passed} passed, {failed} failed, {skipped} skipped | {ledger} | {}.",
            plan.agents
        );
        all_passed &= failed == 0 && skipped == 0;
    }
    println!(
        "Scenes {:.3} s | total {:.3} s.",
        running.elapsed().as_secs_f64(),
        started.elapsed().as_secs_f64()
    );
    Ok(all_passed)
}

#[derive(Clone, Default)]
struct RunCounts {
    passed: usize,
    checked: usize,
}

#[derive(Clone, Default)]
struct EventRun {
    started: bool,
    calls: usize,
    healthy: usize,
    passed: bool,
    invalid: bool,
}

fn record_events(stdout: &str, names: &[String], totals: &mut [RunCounts]) -> bool {
    if names.is_empty() {
        return true;
    }
    let mut events = vec![EventRun::default(); names.len()];
    let mut active: Option<usize> = None;
    let mut valid = true;
    for line in stdout.lines() {
        if let Some(name) = line.strip_prefix("EVENT BEGIN ") {
            if let Some(index) = active.take() {
                events[index].invalid = true;
                valid = false;
            }
            if let Some(index) = names.iter().position(|event| event == name) {
                events[index].invalid |= events[index].started;
                events[index].started = true;
                active = Some(index);
            } else {
                valid = false;
            }
        } else if let Some(name) = line.strip_prefix("EVENT PASS ") {
            if let Some(index) = active.take() {
                let event = &mut events[index];
                event.invalid |= names[index] != name || event.calls != 1 || event.healthy != 1;
                event.passed = !event.invalid;
            } else {
                valid = false;
            }
        } else if matches!(line, "CHECK team_alive BEGIN" | "CHECK team_alive PASS") {
            if let Some(index) = active {
                let event = &mut events[index];
                if line.ends_with("BEGIN") {
                    event.calls += 1;
                } else {
                    event.healthy += 1;
                    event.invalid |= event.calls != 1;
                }
            } else {
                valid = false;
            }
        }
    }
    for (event, total) in events.iter().zip(totals) {
        let passed = event.passed && !event.invalid;
        total.checked += usize::from(event.calls != 0);
        total.passed += usize::from(passed);
        valid &= passed;
    }
    valid
}

enum SceneResult {
    Passed,
    Failed,
    Skipped,
}

#[derive(Clone, Deserialize)]
struct SignalRecord {
    id: usize,
    elapsed_ms: u64,
    signal: String,
    state: String,
    detail: String,
}

impl SignalRecord {
    fn describe(&self) -> String {
        if self.detail.is_empty() {
            format!("{} (+{} ms)", self.signal, self.elapsed_ms)
        } else {
            format!("{} (+{} ms, {})", self.signal, self.elapsed_ms, self.detail)
        }
    }
}

fn failure_evidence(stdout: &str) -> String {
    let mut pending = BTreeMap::new();
    let mut last_seen = None;
    let mut blocked = None;
    let mut seat_failure = None;
    for line in stdout.lines() {
        if line.starts_with("EVENT BEGIN ") || line.starts_with("EVENT PASS ") {
            pending.clear();
            last_seen = None;
            blocked = None;
            seat_failure = None;
        }
        let Some(record) = line
            .strip_prefix("TRACE ")
            .and_then(|json| serde_json::from_str::<SignalRecord>(json).ok())
        else {
            continue;
        };
        match record.state.as_str() {
            "begin" => {
                pending.insert(record.id, record);
            }
            "seen" => {
                pending.remove(&record.id);
                last_seen = Some(record);
            }
            "missing" | "tool" | "product" => {
                pending.remove(&record.id);
                if (record.signal == "seat temporarily unavailable" && record.state == "product")
                    || (record.signal == "seated conversation" && record.state == "tool")
                {
                    seat_failure = Some((record.clone(), last_seen.clone()));
                }
                blocked = Some((record, last_seen.clone()));
            }
            _ => {}
        }
    }
    let (unresolved, observed) = match seat_failure.as_ref().or(blocked.as_ref()) {
        Some((failure, observed)) => (Some(failure), observed.as_ref()),
        None => (pending.values().next_back(), last_seen.as_ref()),
    };
    let class = match unresolved.map(|record| record.state.as_str()) {
        Some("tool") => "tool",
        Some("product")
            if unresolved.is_some_and(|record| record.signal == "seat temporarily unavailable") =>
        {
            "product (rebuild stage 2)"
        }
        Some("product") => "product",
        _ => "undetermined",
    };
    let observed = observed.map_or_else(|| String::from("none recorded"), SignalRecord::describe);
    let missing = unresolved.map_or_else(
        || String::from("no specific signal recorded"),
        SignalRecord::describe,
    );
    format!("{class} | last observed: {observed} | missing or failed: {missing}")
}

fn run_scene(
    mut command: Command,
    context: &str,
    events: &[String],
    event_totals: &mut [RunCounts],
) -> io::Result<(SceneResult, bool)> {
    println!("RUN {context}");
    let started = Instant::now();
    let output = match command.output() {
        Ok(output) => output,
        Err(error) => {
            eprintln!(
                "FAIL {context} | tool | last observed: none recorded | missing or failed: scene process could not start: {error}"
            );
            return Ok((SceneResult::Failed, false));
        }
    };
    io::stdout().write_all(&output.stdout)?;
    io::stderr().write_all(&output.stderr)?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let calls = stdout
        .lines()
        .filter(|line| *line == "CHECK team_alive BEGIN")
        .count();
    let healthy = stdout
        .lines()
        .filter(|line| *line == "CHECK team_alive PASS")
        .count();
    let event_success = record_events(&stdout, events, event_totals);
    let checked = calls != 0;
    let seconds = started.elapsed().as_secs_f64();
    if output.status.code() == Some(77) {
        let reason = stdout
            .lines()
            .chain(stderr.lines())
            .find(|line| line.starts_with("SKIP "))
            .unwrap_or("scene prerequisites are unavailable");
        println!("SKIP {context} | {seconds:.3} s | team_alive {healthy}/{calls} | {reason}");
        return Ok((SceneResult::Skipped, checked));
    }
    if output.status.success() && checked && calls == healthy && event_success {
        println!("PASS {context} | {seconds:.3} s | team_alive {healthy}/{calls}");
        return Ok((SceneResult::Passed, checked));
    }
    let reason = if !output.status.success() {
        "scene exited unsuccessfully"
    } else if !event_success {
        "a registered event did not pass with exactly one working Team check"
    } else {
        "scene did not finish every working Team check"
    };
    let evidence = failure_evidence(&stdout);
    let summary = format!(
        "FAIL {context} | {seconds:.3} s | team_alive {healthy}/{calls} | {reason} | {evidence}"
    );
    eprintln!("{summary}");
    let log = tempfile::Builder::new()
        .prefix("azami-e2e-failed-")
        .suffix(".log")
        .tempfile();
    let saved = log.and_then(|mut log| {
        writeln!(log, "{summary}\nExit status: {}", output.status)?;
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
    Ok((SceneResult::Failed, checked))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seat_failure_keeps_its_class_when_a_dependent_wait_is_missing() {
        let stderr_trace = concat!(
            "TRACE {\"id\":1,\"elapsed_ms\":10,\"signal\":\"CLI member/show result\",\"state\":\"seen\",\"detail\":\"exit 15\"}\n",
            "TRACE {\"id\":2,\"elapsed_ms\":11,\"signal\":\"seat temporarily unavailable\",\"state\":\"product\",\"detail\":\"previously verified seat refused the CLI\"}\n",
            "TRACE {\"id\":3,\"elapsed_ms\":12,\"signal\":\"window publication\",\"state\":\"missing\",\"detail\":\"\"}\n",
        );
        let result = failure_evidence(stderr_trace);
        assert!(result.starts_with("product (rebuild stage 2)"));
        assert!(result.contains("previously verified seat refused the CLI"));
        assert!(
            failure_evidence(&format!("{stderr_trace}EVENT BEGIN another\n"))
                .starts_with("undetermined")
        );
        let fixture = stderr_trace
            .replace("seat temporarily unavailable", "seated conversation")
            .replace("\"state\":\"product\"", "\"state\":\"tool\"");
        assert!(failure_evidence(&fixture).starts_with("tool |"));
    }

    #[test]
    fn failure_evidence_distinguishes_unseen_publication_from_a_failed_fixture_tool() {
        let inventory = concat!(
            "TRACE {\"id\":1,\"elapsed_ms\":40,\"signal\":\"window publication\",\"state\":\"begin\",\"detail\":\"\"}\n",
            "TRACE {\"id\":2,\"elapsed_ms\":44,\"signal\":\"CLI pane/list result\",\"state\":\"seen\",\"detail\":\"exit 6\"}\n",
            "TRACE {\"id\":1,\"elapsed_ms\":45,\"signal\":\"window publication\",\"state\":\"missing\",\"detail\":\"\"}\n",
        );
        assert_eq!(
            failure_evidence(inventory),
            "undetermined | last observed: CLI pane/list result (+44 ms, exit 6) | missing or failed: window publication (+45 ms)"
        );

        let identity = concat!(
            "TRACE {\"id\":1,\"elapsed_ms\":42,\"signal\":\"window publication\",\"state\":\"seen\",\"detail\":\"requested targets are visible\"}\n",
            "TRACE {\"id\":2,\"elapsed_ms\":44,\"signal\":\"Member identity in the seated conversation\",\"state\":\"begin\",\"detail\":\"\"}\n",
            "TRACE {\"id\":3,\"elapsed_ms\":45,\"signal\":\"CLI member/show result\",\"state\":\"seen\",\"detail\":\"exit 15\"}\n",
        );
        assert_eq!(
            failure_evidence(identity),
            "undetermined | last observed: CLI member/show result (+45 ms, exit 15) | missing or failed: Member identity in the seated conversation (+44 ms)"
        );

        let fixture = concat!(
            "TRACE {\"id\":1,\"elapsed_ms\":10,\"signal\":\"fixture control prompt\",\"state\":\"seen\",\"detail\":\"submitted\"}\n",
            "TRACE {\"id\":2,\"elapsed_ms\":30,\"signal\":\"fixture CLI connection\",\"state\":\"tool\",\"detail\":\"listener closed\"}\n",
            "TRACE {\"id\":3,\"elapsed_ms\":31,\"signal\":\"CLI pane/list result\",\"state\":\"seen\",\"detail\":\"exit 0\"}\n",
        );
        assert_eq!(
            failure_evidence(fixture),
            "tool | last observed: fixture control prompt (+10 ms, submitted) | missing or failed: fixture CLI connection (+30 ms, listener closed)"
        );

        let product = concat!(
            "TRACE {\"id\":1,\"elapsed_ms\":20,\"signal\":\"CLI member/show result\",\"state\":\"seen\",\"detail\":\"exit 0\"}\n",
            "TRACE {\"id\":2,\"elapsed_ms\":30,\"signal\":\"working Team contract\",\"state\":\"product\",\"detail\":\"wrong Member\"}\n",
        );
        assert_eq!(
            failure_evidence(product),
            "product | last observed: CLI member/show result (+20 ms, exit 0) | missing or failed: working Team contract (+30 ms, wrong Member)"
        );
    }

    #[test]
    fn events_preserve_completed_work_and_require_one_team_check() {
        let names = ["first".to_owned(), "second".to_owned()];
        let mut totals = vec![RunCounts::default(); names.len()];
        let first =
            "EVENT BEGIN first\nCHECK team_alive BEGIN\nCHECK team_alive PASS\nEVENT PASS first\n";
        let second = "EVENT BEGIN second\nCHECK team_alive BEGIN\nCHECK team_alive PASS\nEVENT PASS second\n";
        assert!(record_events(
            &format!("{first}{second}"),
            &names,
            &mut totals
        ));
        assert!(!record_events(first, &names, &mut totals));
        assert!(!record_events(
            &format!("{first}EVENT BEGIN second\nCHECK team_alive BEGIN\n"),
            &names,
            &mut totals,
        ));
        assert!(!record_events(
            &format!(
                "{first}EVENT BEGIN second\nCHECK team_alive BEGIN\nCHECK team_alive PASS\nCHECK team_alive BEGIN\nCHECK team_alive PASS\nEVENT PASS second\n"
            ),
            &names,
            &mut totals,
        ));
        assert_eq!((totals[0].passed, totals[0].checked), (4, 4));
        assert_eq!((totals[1].passed, totals[1].checked), (1, 3));
    }

    #[test]
    fn provider_omission_does_not_skip_a_working_scene() -> io::Result<()> {
        const FIXTURE: &str = "AZAMI_E2E_PROVIDER_OMISSION_FIXTURE";
        if std::env::var_os(FIXTURE).is_some() {
            println!("SKIP unavailable provider");
            println!("CHECK team_alive BEGIN");
            println!("CHECK team_alive PASS");
            return Ok(());
        }
        let mut command = Command::new(std::env::current_exe()?);
        command
            .args([
                "--exact",
                "e2e::tests::provider_omission_does_not_skip_a_working_scene",
                "--nocapture",
            ])
            .env(FIXTURE, "1");
        let (result, checked) = run_scene(command, "provider omission", &[], &mut [])?;
        assert!(matches!(result, SceneResult::Passed) && checked);
        Ok(())
    }

    #[test]
    fn run_counts_and_stage_matrix() -> io::Result<()> {
        let parse = |args: &[&str]| Options::parse(args.iter().map(ToString::to_string));
        assert_eq!(parse(&[])?.plans[0].runs, QUICK_RUNS);
        assert_eq!(
            parse(&["--runs", &counts::FIX_VERIFICATION_RUNS.to_string()])?.plans[0].runs,
            counts::FIX_VERIFICATION_RUNS
        );
        assert_eq!(
            parse(&["--stage", "confidence"])?.plans[0].runs,
            CONFIDENCE_RUNS
        );
        let release = parse(&["--stage", "release"])?;
        assert_eq!(
            release
                .plans
                .iter()
                .map(|plan| (plan.ledger.as_str(), plan.agents.as_str(), plan.runs))
                .collect::<Vec<_>>(),
            [
                ("sqlite", "substitute", CONFIDENCE_RUNS),
                ("sqlite", "real", REAL_RUNS),
                ("postgres", "substitute", QUICK_RUNS),
            ]
        );
        assert_eq!(release.plans[1].runs_for("message/write"), REAL_RUNS);
        assert_eq!(release.plans[1].runs_for("member/show"), QUICK_RUNS);
        assert!(parse(&["--runs", "0"]).is_err());
        assert!(parse(&["--stage", "quick", "--runs", "1"]).is_err());
        Ok(())
    }
}
