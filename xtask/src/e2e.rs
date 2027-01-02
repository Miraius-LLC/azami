use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Write as _},
    path::{Path, PathBuf},
    process::{Command, ExitCode, Output, Stdio},
    sync::{Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

use serde::Deserialize;

#[path = "../../tests/e2e/src/counts.rs"]
#[allow(dead_code, reason = "the scenario sizes are used by the E2E crate")]
mod counts;

#[path = "e2e_inventory.rs"]
mod inventory;

use counts::{CONFIDENCE_RUNS, DEFAULT_JOBS, QUICK_RUNS, REAL_RUNS};
use inventory::{Installed, Tool};

const USAGE: &str = "cargo xtask e2e [family[/verb] | --list] [--azami PATH] [--ledger sqlite|postgres] [--agents COORDINATOR[,MEMBER]] [--real | --substitute] [--jobs N] [--members N] [--runs N | --stage quick|confidence|release]";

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
    agents: Option<Vec<String>>,
    jobs: usize,
    members: usize,
    plans: Vec<Plan>,
}

#[derive(Debug, PartialEq, Eq)]
struct Plan {
    ledger: String,
    mode: &'static str,
    roles: RoleCoverage,
    runs: usize,
    repeat_core_only: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum RoleCoverage {
    All,
    Mixed,
    Quick,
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
            agents: None,
            jobs: DEFAULT_JOBS,
            members: counts::MEMBER_WINDOWS,
            plans: Vec::new(),
        };
        let (mut ledger, mut mode, mut runs, mut stage, mut jobs) = (None, None, None, None, None);
        let mut members = None;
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
                "--agents" if options.agents.is_none() => {
                    let names = args.next().ok_or_else(invalid)?;
                    let names = names.split(',').map(str::to_owned).collect::<Vec<_>>();
                    if names.len() > 2 || names.iter().any(String::is_empty) {
                        return Err(io::Error::other("--agents expects COORDINATOR[,MEMBER]"));
                    }
                    options.agents = Some(names);
                }
                "--real" if mode.is_none() => mode = Some("real"),
                "--substitute" if mode.is_none() => mode = Some("substitute"),
                "--runs" if runs.is_none() => runs = Some(positive(args.next(), "--runs")?),
                "--jobs" if jobs.is_none() => jobs = Some(positive(args.next(), "--jobs")?),
                "--members" if members.is_none() => {
                    members = Some(positive(args.next(), "--members")?);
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
        if stage.is_some() && (runs.is_some() || members.is_some()) {
            return Err(io::Error::other("--stage defines --runs and --members"));
        }
        use RoleCoverage::{All, Mixed, Quick};
        let plan = |ledger: &str, mode, runs, repeat_core_only, roles| Plan {
            ledger: ledger.into(),
            mode,
            runs,
            repeat_core_only,
            roles,
        };
        let runs = runs.unwrap_or(QUICK_RUNS);
        options.jobs = jobs.unwrap_or(DEFAULT_JOBS);
        options.members = members.unwrap_or(counts::MEMBER_WINDOWS);
        if options.members < counts::MEMBER_WINDOWS {
            return Err(io::Error::other(format!(
                "--members requires at least {}",
                counts::MEMBER_WINDOWS
            )));
        }
        options.plans = match stage.as_deref() {
            None => vec![
                plan("sqlite", "substitute", runs, false, All),
                plan("sqlite", "real", runs, false, All),
                plan("postgres", "substitute", runs, false, Mixed),
            ],
            Some("quick") => vec![plan("sqlite", "substitute", QUICK_RUNS, false, Quick)],
            Some("confidence") => vec![plan("sqlite", "substitute", CONFIDENCE_RUNS, false, All)],
            Some("release") => vec![
                plan("sqlite", "substitute", CONFIDENCE_RUNS, false, All),
                plan("sqlite", "real", REAL_RUNS, true, All),
                plan("postgres", "substitute", QUICK_RUNS, false, All),
            ],
            Some(_) => return Err(invalid()),
        };
        options.plans.retain(|plan| {
            ledger.as_ref().is_none_or(|ledger| *ledger == plan.ledger)
                && mode.is_none_or(|mode| mode == plan.mode)
        });
        if options.plans.is_empty() {
            return Err(io::Error::other(
                "No E2E plan matches the requested filters",
            ));
        }
        Ok(options)
    }
}

fn positive(value: Option<String>, option: &str) -> io::Result<usize> {
    value
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|&value| value > 0)
        .ok_or_else(|| io::Error::other(format!("{option} requires a positive integer")))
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
    Plugin {
        package: String,
        executable: PathBuf,
    },
}

impl Suite {
    fn command(&self, azami: &Path, selection: &str, plan: &Plan) -> Command {
        let executable = match self {
            Self::Plain(executable) | Self::Plugin { executable, .. } => executable,
        };
        let mut command = Command::new(executable);
        command
            .arg(azami)
            .arg(selection)
            .env("AZAMI_E2E_LEDGER", &plan.ledger)
            .env("AZAMI_E2E_AGENTS", plan.mode);
        command
    }

    fn label(&self) -> &str {
        match self {
            Self::Plain(_) => "ordinary terminals",
            Self::Plugin { package, .. } => package,
        }
    }
}

fn build_example(package: String) -> io::Result<Suite> {
    let output = cargo()
        .args([
            "build",
            "--locked",
            "-p",
            &package,
            "--example",
            "e2e",
            "--message-format=json",
        ])
        .stderr(Stdio::inherit())
        .output()?;
    let mut executable = None;
    for line in output
        .stdout
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
    {
        let item: serde_json::Value = serde_json::from_slice(line)?;
        if let Some(message) = item["message"]["rendered"].as_str() {
            eprint!("{message}");
        }
        if let Some(path) = item["executable"].as_str()
            && item["target"]["name"] == "e2e"
        {
            executable = Some(PathBuf::from(path));
        }
    }
    let executable = executable
        .filter(|_| output.status.success())
        .ok_or_else(|| io::Error::other(format!("could not build the {package} E2E example")))?;
    Ok(Suite::Plugin {
        package,
        executable,
    })
}

fn cargo() -> Command {
    let mut command = super::cargo_environment::cargo();
    command.current_dir(super::workspace_root());
    command
}

fn check(options: &Options) -> io::Result<bool> {
    let started = Instant::now();
    let selector = options.selector.as_deref();
    let metadata = cargo()
        .args(["metadata", "--locked", "--no-deps", "--format-version", "1"])
        .output()?;
    if !metadata.status.success() {
        return Err(io::Error::other(String::from_utf8_lossy_owned(
            metadata.stderr,
        )));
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
    for package in metadata.packages.into_iter().filter(|package| {
        package.manifest_path.starts_with(&plugins)
            && package.targets.iter().any(|target| {
                target.name == "e2e" && target.kind.iter().any(|kind| kind == "example")
            })
    }) {
        suites.push(build_example(package.name)?);
    }

    let mut selected = Vec::new();
    let mut registrations = Vec::new();
    let mut hosts = BTreeMap::new();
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
        for name in list.lines().filter(|name| !name.is_empty()) {
            let mut fields = name.split('\t');
            let scenario = fields.next().unwrap_or_default();
            if scenario == "@agent" {
                registrations.push(Tool::parse(&fields.collect::<Vec<_>>())?);
                continue;
            }
            if scenario == "@host" {
                hosts.insert(suite.label(), Tool::parse(&fields.collect::<Vec<_>>())?);
                continue;
            }
            let mut distinct = false;
            let mut required_mode = None;
            let mut sized = false;
            let mut fixture = false;
            let mut fixture_recipient = false;
            let mut event_mode = EventMode::Always;
            let mut unsupported = None;
            let mut events = Vec::new();
            for event in fields {
                if let Some(reason) = event.strip_prefix("@skip=") {
                    unsupported = Some(reason.to_owned());
                    continue;
                }
                match event {
                    "@distinct" => {
                        distinct = true;
                        continue;
                    }
                    "@fixture-recipient" => {
                        fixture_recipient = true;
                        continue;
                    }
                    "@fixture" => {
                        fixture = true;
                        continue;
                    }
                    "@members" => {
                        sized = true;
                        continue;
                    }
                    "@controlled-events" => {
                        event_mode = EventMode::Controlled;
                        continue;
                    }
                    "@real-events" => {
                        event_mode = EventMode::Real;
                        continue;
                    }
                    "@substitute" | "@real" => {
                        required_mode = Some(if event == "@real" {
                            "real"
                        } else {
                            "substitute"
                        });
                        continue;
                    }
                    _ => {}
                }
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
            if selector.is_none_or(|filter| {
                matches!(filter, "--list" | "--help") || matches_selector(scenario, filter)
            }) {
                selected.push(Scenario {
                    suite,
                    name: scenario.into(),
                    events: events.into_iter().map(str::to_owned).collect(),
                    distinct,
                    required_mode,
                    sized,
                    fixture,
                    fixture_recipient,
                    event_mode,
                    unsupported,
                });
            }
        }
    }
    let definitions = super::workspace_root().join("packages/agent-runtime/definitions");
    let mut unsupported = Vec::new();
    for file in std::fs::read_dir(definitions)? {
        let path = file?.path();
        if path
            .extension()
            .is_some_and(|extension| extension == "toml")
            && let Some(id) = path.file_stem().and_then(|id| id.to_str())
            && !registrations.iter().any(|tool| tool.name == id)
        {
            unsupported.push(id.to_owned());
        }
    }
    unsupported.sort_unstable();
    for id in unsupported {
        println!("AGENT {id} | SKIP no E2E launcher is registered");
    }
    let names = registrations
        .iter()
        .map(|tool| tool.executable.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    if selector == Some("--help") {
        println!("{USAGE}\nAgents: {names}");
        return Ok(!discovery_failed);
    }
    let requested = options.agents.as_deref();
    let tools = match requested {
        Some(requested) => requested
            .iter()
            .map(|name| {
                registrations
                    .iter()
                    .find(|tool| &tool.executable == name)
                    .ok_or_else(|| {
                        io::Error::other(format!("Unknown agent {name:?}. Choose from: {names}"))
                    })
            })
            .collect::<io::Result<Vec<_>>>()?,
        None => registrations
            .iter()
            .filter(|tool| !tool.supports("fixture-only"))
            .collect(),
    };
    let has_fixture_recipient = requested.is_some()
        && tools
            .last()
            .is_some_and(|tool| tool.supports("fixture-only"));
    selected.retain(|scene| !scene.fixture_recipient || has_fixture_recipient);
    if selected.is_empty() {
        eprintln!("No end-to-end scenarios matched.");
        return Ok(false);
    }
    if selector == Some("--list") {
        println!(
            "Agents: {names} (--agents COORDINATOR[,MEMBER]); use --real or --substitute to select a mode."
        );
        for plan in &options.plans {
            for group in groups(&tools, |tool| tool, plan, requested.is_some()) {
                println!(
                    "TEAM {} | {} | {}",
                    plan.ledger,
                    plan.mode,
                    role_label(group)
                );
            }
        }
        for Scenario {
            suite,
            name,
            events,
            distinct,
            required_mode,
            sized,
            event_mode: _,
            fixture: _,
            fixture_recipient: _,
            unsupported,
        } in selected
        {
            let distinct = if distinct { " | distinct agents" } else { "" };
            let mode = required_mode.map_or_else(String::new, |mode| format!(" | {mode} only"));
            let members = if sized { " | supports --members" } else { "" };
            println!("{name}\t{}{distinct}{mode}{members}", suite.label());
            if let Some(reason) = unsupported {
                println!("  SKIP {reason}");
            }
            for event in events {
                println!("  {event}");
            }
        }
        return Ok(!discovery_failed);
    }
    let mut probes = BTreeMap::new();
    for tool in &tools {
        probes.entry(&tool.name).or_insert_with(|| {
            let probe = if tool.supports("fixture-only") {
                Ok(Installed {
                    path: executable("azami-e2e-peer"),
                    version: "offline E2E fixture".into(),
                })
            } else {
                tool.probe()
            };
            print_tool(&tool.executable, &probe);
            probe
        });
    }
    let mut active = Vec::new();
    for tool in tools {
        match &probes[&tool.name] {
            Ok(installed) => active.push((tool, installed)),
            Err(reason) if requested.is_some() => return Err(io::Error::other(reason.to_string())),
            Err(_) => {}
        }
    }
    if active.is_empty() {
        return Err(io::Error::other("No registered agent CLI is installed."));
    }
    let hosts = hosts
        .iter()
        .map(|(suite, tool)| {
            let probe = if cfg!(windows) {
                Err(io::Error::other("Windows has no Herdr E2E launcher"))
            } else {
                tool.probe()
            };
            print_tool(&tool.executable, &probe);
            (*suite, probe)
        })
        .collect::<BTreeMap<_, _>>();
    let postgres = options
        .plans
        .iter()
        .any(|plan| plan.ledger == "postgres")
        .then(|| {
            if cfg!(windows) {
                Err(io::Error::other(
                    "Windows World requires a forwarded SQLite Server",
                ))
            } else {
                inventory::postgres()
            }
        });
    if let Some(probe) = &postgres {
        print_tool("PostgreSQL 19", probe);
    }
    print_machine();
    println!(
        "Jobs: {} | Requested Members: {}",
        options.jobs, options.members
    );
    let running = Instant::now();
    let mut prepared = Vec::new();
    for plan in &options.plans {
        prepared.push(prepare(
            &selected,
            &hosts,
            postgres.as_ref(),
            &active,
            requested.is_some(),
            options.members,
            plan,
        ));
    }
    if prepared.iter().all(|(_, runs, _, _)| runs.is_empty()) {
        let reasons = prepared.into_iter().flat_map(|(.., reasons)| reasons);
        return Ok(named_scene_ran(selector, 0, &reasons.collect()) && !discovery_failed);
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
    let mut all_passed = !discovery_failed;
    let mut executed = 0;
    let mut reasons = BTreeSet::new();
    for (plan, (ledger, planned, mut skipped, mut unplanned)) in options.plans.iter().zip(prepared)
    {
        let database = postgres.as_ref().filter(|_| plan.ledger == "postgres");
        let mut totals = planned
            .iter()
            .map(|scene| SceneTotals {
                passes: 0,
                checks: 0,
                unreached: 0,
                unreached_reasons: BTreeSet::new(),
                events: vec![RunCounts::default(); scene.events.len()],
            })
            .collect::<Vec<_>>();
        let pending = planned
            .iter()
            .enumerate()
            .flat_map(|(index, scene)| (1..=scene.runs).map(move |run| (index, run)))
            .collect::<Vec<_>>();
        run_concurrently(
            pending.into_iter(),
            options.jobs,
            |(index, run)| {
                let scene = &planned[index];
                let host = hosts
                    .get(scene.suite.label())
                    .and_then(|probe| probe.as_ref().ok());
                let database = database.and_then(|probe| probe.as_ref().ok());
                let started = Instant::now();
                let output = scene.command(&azami, plan, host, database).output();
                (index, run, output, started.elapsed())
            },
            |(index, run, output, elapsed)| {
                let scene = &planned[index];
                let context = &scene.context;
                let runs = scene.runs;
                let attempt = format!(
                    "{context} | {} | {}/{} | run {run}/{runs}",
                    version.trim(),
                    std::env::consts::OS,
                    std::env::consts::ARCH,
                );
                let total = &mut totals[index];
                let (outcome, checked) =
                    report_scene(output, elapsed, &attempt, scene.events, &mut total.events)?;
                if matches!(outcome, SceneResult::Failed) {
                    let executable = azami.display().to_string().replace('\'', "'\\''");
                    let agents = scene.agents_argument();
                    let members = scene
                        .members
                        .map_or_else(String::new, |count| format!(" --members {count}"));
                    eprintln!(
                        "  cargo xtask e2e {} --azami '{executable}' --ledger {} --{} --agents {agents}{members}",
                        scene.name, plan.ledger, plan.mode,
                    );
                }
                total.passes += usize::from(matches!(outcome, SceneResult::Passed));
                total.checks += usize::from(checked);
                if let SceneResult::Unreached(reason) = outcome {
                    total.unreached += 1;
                    total.unreached_reasons.insert(reason);
                }
                Ok(())
            },
        )?;
        let mut passed = 0;
        let mut failed = 0;
        for (scene, total) in planned.iter().zip(totals) {
            let Scheduled {
                context,
                events,
                runs,
                ..
            } = scene;
            let SceneTotals {
                passes,
                checks,
                unreached,
                mut unreached_reasons,
                events: event_totals,
            } = total;
            let explained = unreached_reasons
                .iter()
                .map(|reason| format!(" | unreached: {reason}"))
                .collect::<String>();
            println!(
                "SCENE {context} | {passes}/{runs} passed | {unreached} unreached | reached team_alive {checks}/{runs}{explained}"
            );
            reasons.append(&mut unreached_reasons);
            for (event, totals) in events.iter().zip(event_totals) {
                println!(
                    "EVENT {context} | {event} | {}/{runs} passed | reached team_alive {}/{runs}",
                    totals.passed, totals.checked,
                );
            }
            passed += passes;
            failed += runs - passes - unreached;
            skipped += unreached;
        }
        println!(
            "{passed} passed, {failed} failed, {skipped} unexecuted | {ledger} | {}.",
            plan.mode
        );
        all_passed &= failed == 0;
        executed += passed + failed;
        reasons.append(&mut unplanned);
    }
    all_passed &= named_scene_ran(selector, executed, &reasons);
    println!(
        "Scenes {:.3} s | total {:.3} s.",
        running.elapsed().as_secs_f64(),
        started.elapsed().as_secs_f64()
    );
    Ok(all_passed)
}

struct Scenario<'a> {
    suite: &'a Suite,
    name: String,
    events: Vec<String>,
    distinct: bool,
    required_mode: Option<&'static str>,
    sized: bool,
    fixture: bool,
    fixture_recipient: bool,
    event_mode: EventMode,
    unsupported: Option<String>,
}

enum EventMode {
    Always,
    Controlled,
    Real,
}

struct Scheduled<'a> {
    suite: &'a Suite,
    name: &'a str,
    events: &'a [String],
    context: String,
    team: String,
    group: [Agent<'a>; 2],
    runs: usize,
    controlled: bool,
    members: Option<usize>,
}

impl Scheduled<'_> {
    fn command(
        &self,
        azami: &Path,
        plan: &Plan,
        host: Option<&Installed>,
        database: Option<&Installed>,
    ) -> Command {
        let mut command = self.suite.command(azami, self.name, plan);
        let [lead, member] = self.group;
        command
            .env(
                "AZAMI_E2E_TEAM",
                format!("{},{}", lead.0.name, member.0.name),
            )
            .env(
                "AZAMI_E2E_CONTROLLED",
                if self.controlled { "1" } else { "0" },
            );
        if let Some(members) = self.members {
            command.env("AZAMI_E2E_MEMBERS", members.to_string());
        }
        for (tool, installed) in self.group {
            command.env(&tool.override_key, &installed.path);
        }
        if let Some(host) = host {
            command.env("AZAMI_E2E_HOST", &host.path);
        }
        if let Some(database) = database {
            command.env("AZAMI_E2E_POSTGRES_BIN", &database.path);
        }
        command
    }

    fn agents_argument(&self) -> &str {
        let [lead, member] = self.group;
        if lead.0.name == member.0.name {
            &lead.0.executable
        } else {
            &self.team
        }
    }
}

struct SceneTotals {
    passes: usize,
    checks: usize,
    unreached: usize,
    unreached_reasons: BTreeSet<String>,
    events: Vec<RunCounts>,
}

fn run_concurrently<T: Send, O: Send>(
    pending: impl ExactSizeIterator<Item = T> + Send,
    jobs: usize,
    run: impl Fn(T) -> O + Sync,
    mut report: impl FnMut(O) -> io::Result<()>,
) -> io::Result<()> {
    let workers = jobs.min(pending.len());
    let pending = Mutex::new(pending);
    thread::scope(|scope| {
        let (send, receive) = mpsc::channel();
        for _ in 0..workers {
            let send = send.clone();
            let (pending, run) = (&pending, &run);
            thread::Builder::new().spawn_scoped(scope, move || {
                loop {
                    let next = pending.lock().expect("scene queue").next();
                    let Some(attempt) = next else { break };
                    if send.send(run(attempt)).is_err() {
                        break;
                    }
                }
            })?;
        }
        drop(send);
        for completed in receive {
            report(completed)?;
        }
        Ok(())
    })
}

fn print_machine() {
    let system = sysinfo::System::new_with_specifics(
        sysinfo::RefreshKind::nothing()
            .with_cpu(sysinfo::CpuRefreshKind::nothing())
            .with_memory(sysinfo::MemoryRefreshKind::nothing().with_ram()),
    );
    let (cpu, cores, memory) = system.as_ref().map_or_else(
        |_| {
            (
                std::env::consts::ARCH,
                thread::available_parallelism()
                    .map_or_else(|_| "unknown".into(), |n| n.to_string()),
                "unknown".into(),
            )
        },
        |system| {
            (
                system
                    .cpus()
                    .first()
                    .map_or(std::env::consts::ARCH, sysinfo::Cpu::brand),
                system.cpus().len().to_string(),
                format!(
                    "{:.2} GiB",
                    system.total_memory() as f64 / (1024.0 * 1024.0 * 1024.0)
                ),
            )
        },
    );
    println!(
        "Machine: {}/{} | OS version: {} | CPU: {cpu} | logical CPUs: {cores} | RAM: {memory}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        sysinfo::System::os_version()
            .as_deref()
            .unwrap_or("unknown"),
    );
}

fn prepare<'a>(
    selected: &'a [Scenario<'a>],
    hosts: &BTreeMap<&str, io::Result<Installed>>,
    postgres: Option<&io::Result<Installed>>,
    active: &[Agent<'a>],
    explicit: bool,
    requested_members: usize,
    plan: &Plan,
) -> (&'static str, Vec<Scheduled<'a>>, usize, BTreeSet<String>) {
    let groups = groups(active, |agent| agent.0, plan, explicit);
    let ledger = if plan.ledger == "postgres" {
        "PostgreSQL 19"
    } else {
        "SQLite"
    };
    let database = postgres.filter(|_| plan.ledger == "postgres");
    let mut planned = Vec::new();
    let mut skipped = 0;
    let mut unplanned = BTreeSet::new();
    for Scenario {
        suite,
        name,
        events,
        distinct,
        required_mode,
        sized,
        fixture,
        fixture_recipient: _,
        event_mode,
        unsupported,
    } in selected
    {
        let mut reasons = Vec::new();
        if !cfg!(any(target_os = "linux", target_os = "macos", windows)) {
            reasons.push("the scenario runner requires Unix controlling terminals".into());
        }
        if let Some(reason) = unsupported {
            reasons.push(reason.to_owned());
        }
        if cfg!(windows)
            && matches!(suite, Suite::Plain(_))
            && std::env::var_os("AZAMI_E2E_WINDOWS_HANDOFF").is_none()
        {
            reasons.push("no isolated Windows Server handoff was configured".into());
        }
        let host = hosts.get(suite.label());
        for probe in [host, database].into_iter().flatten() {
            if let Err(reason) = probe {
                reasons.push(reason.to_string());
            }
        }
        if let Some(mode) = required_mode
            && plan.mode != *mode
        {
            let reason = if *mode == "substitute" {
                "the scene needs controlled substitute inputs"
            } else {
                "the scene requires real agents"
            };
            reasons.push(reason.into());
        }
        if groups.is_empty() {
            reasons.push("no selected agent supports this execution mode".into());
        }
        let groups = if groups.is_empty() {
            vec![None]
        } else {
            groups.iter().map(Some).collect()
        };
        for group in groups {
            let runs = plan.runs_for(name);
            let team = group
                .map(|group| format!("{},{}", group[0].0.executable, group[1].0.executable))
                .unwrap_or_else(|| "none".into());
            let roles = group.map_or_else(
                || "Coordinator: none | Member: none".into(),
                |[lead, member]| role_label([lead.0, member.0]),
            );
            let members = sized.then_some(requested_members);
            let windows = members.map_or_else(
                || "Members: fixed by scene".into(),
                |members| {
                    format!(
                        "Members: {members} | Team windows: {}",
                        members as u128 + counts::COORDINATOR_WINDOWS as u128,
                    )
                },
            );
            let context = format!(
                "{name} | {} | {ledger} | {} | {roles} | {windows}",
                suite.label(),
                plan.mode,
            );
            let mut missing = reasons.clone();
            let fixture_team = group
                .is_some_and(|group| group.iter().any(|(tool, _)| tool.supports("fixture-only")));
            if fixture_team && !fixture {
                missing.push(
                    "the scene is outside the offline fixture's ordinary-terminal coverage".into(),
                );
            }
            if *distinct && group.is_some_and(|group| group[0].0.name == group[1].0.name) {
                missing.push("the scene requires two different agents".into());
            }
            if !missing.is_empty() {
                println!(
                    "SCENE {context} | SKIP {} | {runs} unexecuted",
                    missing.join("; ")
                );
                skipped += runs;
                unplanned.extend(missing);
                continue;
            }
            let group = group.expect("an available team was selected");
            let [lead, member] = group;
            let controlled = !fixture_team
                && plan.mode == "substitute"
                && if name == "message/write" {
                    (lead.0.supports("hold-turn") || lead.0.supports("hold-input"))
                        && (member.0.supports("defer-receipt") || lead.0.supports("defer-receipt"))
                } else {
                    member.0.supports("defer-receipt")
                };
            let unavailable = match event_mode {
                EventMode::Controlled if !controlled => {
                    Some("the assigned roles lack the required turn or Receipt controls")
                }
                EventMode::Real if plan.mode != "real" => Some("requires real agents"),
                _ => None,
            };
            if let Some(reason) = unavailable {
                for event in events {
                    println!("EVENT {context} | {event} | SKIP {reason}");
                }
            }
            let events: &[String] = if unavailable.is_none() { events } else { &[] };
            let events = match events.split_last() {
                Some((event, common))
                    if event == "held-turn-lost-reply" && !lead.0.supports("hold-turn") =>
                {
                    println!(
                        "EVENT {context} | {event} | SKIP requires the Codex queue reply control"
                    );
                    common
                }
                _ => events,
            };
            planned.push(Scheduled {
                suite,
                name,
                events,
                context,
                team,
                group: *group,
                runs,
                controlled,
                members,
            });
        }
    }
    println!(
        "PLAN {ledger} | {} | {} attempts | {skipped} unexecuted",
        plan.mode,
        planned.iter().map(|attempt| attempt.runs).sum::<usize>()
    );
    (ledger, planned, skipped, unplanned)
}

/// Someone who names one scene expects its result, so running none of it is a
/// failure. A family or the whole matrix can leave scenes out.
fn named_scene_ran(selector: Option<&str>, executed: usize, reasons: &BTreeSet<String>) -> bool {
    let Some(scene) = selector.filter(|name| executed == 0 && name.contains('/')) else {
        return true;
    };
    let reasons = reasons.iter().map(String::as_str).collect::<Vec<_>>();
    eprintln!("FAIL {scene} did not run: {}", reasons.join("; "));
    false
}

fn print_tool(name: &str, probe: &io::Result<Installed>) {
    match probe {
        Ok(tool) => println!("AVAILABLE {name} | {}", tool.version),
        Err(reason) => println!("UNAVAILABLE {name} | {reason}"),
    }
}

type Agent<'a> = (&'a Tool, &'a Installed);

fn role_label([lead, member]: [&Tool; 2]) -> String {
    format!(
        "Coordinator: {} | Member: {}",
        lead.executable, member.executable
    )
}

fn groups<'a, T: Copy>(
    installed: &[T],
    tool: impl Fn(T) -> &'a Tool,
    plan: &Plan,
    explicit: bool,
) -> Vec<[T; 2]> {
    let agents = installed
        .iter()
        .copied()
        .filter(|&agent| {
            let tool = tool(agent);
            (explicit || !tool.supports("fixture-only"))
                && (plan.mode != "real" || tool.supports("real"))
        })
        .collect::<Vec<_>>();
    if explicit && agents.len() != installed.len() {
        return Vec::new();
    }
    if let [agent] = agents.as_slice() {
        return vec![[*agent, *agent]];
    }
    if let [lead, member, ..] = agents.as_slice()
        && (explicit || plan.roles == RoleCoverage::Quick)
    {
        return vec![[*lead, *member]];
    }
    let mut groups = Vec::new();
    if plan.roles == RoleCoverage::All {
        groups.extend(agents.iter().map(|&agent| [agent, agent]));
    }
    for (index, &agent) in agents.iter().enumerate() {
        groups.extend(
            agents[index + 1..]
                .iter()
                .flat_map(|&peer| [[agent, peer], [peer, agent]]),
        );
    }
    groups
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

/// A scene exits with this code after it prints `SKIP <scene>: <reason>`.
const SKIPPED: i32 = 77;

enum SceneResult {
    Passed,
    Failed,
    Unreached(String),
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
    let mut specific_failure = None;
    let mut first_failed_event = None;
    for line in stdout.lines() {
        let beginning = line.starts_with("EVENT BEGIN ");
        if beginning || line.starts_with("EVENT PASS ") {
            if beginning && first_failed_event.is_none() {
                first_failed_event = specific_failure.take().or_else(|| blocked.take());
            }
            pending.clear();
            last_seen = None;
            blocked = None;
            specific_failure = None;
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
                    || record.signal == "deleted seat's original Message outcome"
                {
                    specific_failure.get_or_insert_with(|| (record.clone(), last_seen.clone()));
                }
                if blocked
                    .as_ref()
                    .is_none_or(|(failure, _): &(SignalRecord, _)| {
                        failure.state == "missing" && record.state != "missing"
                    })
                {
                    blocked = Some((record, last_seen.clone()));
                }
            }
            _ => {}
        }
    }
    let (unresolved, observed) = match first_failed_event
        .as_ref()
        .or(specific_failure.as_ref())
        .or(blocked.as_ref())
    {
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

fn report_scene(
    output: io::Result<Output>,
    elapsed: Duration,
    context: &str,
    events: &[String],
    event_totals: &mut [RunCounts],
) -> io::Result<(SceneResult, bool)> {
    println!("RUN {context}");
    let output = match output {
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
    let seconds = elapsed.as_secs_f64();
    let scene = context.split(" | ").next().unwrap_or(context);
    let skip = format!("SKIP {scene}: ");
    let explanation = match output.status.code() {
        Some(0) if events.is_empty() => Some("UNREACHED "),
        Some(SKIPPED) => Some(skip.as_str()),
        _ => None,
    };
    if !checked
        && healthy == 0
        && let Some(reason) = explanation
            .and_then(|prefix| stdout.lines().find_map(|line| line.strip_prefix(prefix)))
            .filter(|reason| !reason.trim().is_empty())
    {
        println!("SKIP {context} | {seconds:.3} s | unreached: {reason}");
        return Ok((SceneResult::Unreached(reason.to_owned()), false));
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
        value.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
            && value.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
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

    /// Stop a hung test. A correct run finishes long before this.
    const HANG_GUARD: Duration = Duration::from_secs(20);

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
                .starts_with("product (rebuild stage 2)")
        );
        let fixture = stderr_trace
            .replace("seat temporarily unavailable", "seated conversation")
            .replace("\"state\":\"product\"", "\"state\":\"tool\"");
        assert!(failure_evidence(&fixture).starts_with("tool |"));
    }

    #[test]
    fn failure_evidence_keeps_the_first_failed_event() {
        let trace = concat!(
            "EVENT BEGIN cold\n",
            "TRACE {\"id\":1,\"elapsed_ms\":1,\"signal\":\"cold evidence\",\"state\":\"product\",\"detail\":\"\"}\n",
            "EVENT BEGIN warm\n",
            "TRACE {\"id\":2,\"elapsed_ms\":2,\"signal\":\"recovered probe\",\"state\":\"missing\",\"detail\":\"\"}\n",
            "EVENT PASS warm\n",
            "EVENT BEGIN later\n",
            "TRACE {\"id\":3,\"elapsed_ms\":3,\"signal\":\"later failure\",\"state\":\"tool\",\"detail\":\"\"}\n",
        );
        assert!(failure_evidence(trace).ends_with("cold evidence (+1 ms)"));
        let recovered = trace
            .split_once("EVENT BEGIN later")
            .expect("later event")
            .0;
        assert!(failure_evidence(recovered).ends_with("cold evidence (+1 ms)"));
        let warm_only = recovered
            .split_once("EVENT BEGIN warm")
            .expect("warm event")
            .1;
        assert!(failure_evidence(warm_only).ends_with("no specific signal recorded"));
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
    fn departure_failure_keeps_its_evidence_after_later_team_checks() {
        let trace = concat!(
            "TRACE {\"id\":1,\"elapsed_ms\":40,\"signal\":\"CLI message/list result\",\"state\":\"seen\",\"detail\":\"exit 0\"}\n",
            "TRACE {\"id\":2,\"elapsed_ms\":41,\"signal\":\"deleted seat's original Message outcome\",\"state\":\"product\",\"detail\":\"no input and sender list is unknown\"}\n",
            "TRACE {\"id\":3,\"elapsed_ms\":42,\"signal\":\"Task Receipt\",\"state\":\"seen\",\"detail\":\"observed\"}\n",
            "TRACE {\"id\":4,\"elapsed_ms\":43,\"signal\":\"seat temporarily unavailable\",\"state\":\"product\",\"detail\":\"another seat was refused\"}\n",
        );
        assert_eq!(
            failure_evidence(trace),
            "product | last observed: CLI message/list result (+40 ms, exit 0) | missing or failed: deleted seat's original Message outcome (+41 ms, no input and sender list is unknown)"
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
            &format!("{first}EVENT BEGIN second\nCHECK team_alive BEGIN\nEVENT PASS second\n"),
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
        let started = Instant::now();
        let output = command.output();
        let (result, checked) =
            report_scene(output, started.elapsed(), "provider omission", &[], &mut [])?;
        assert!(matches!(result, SceneResult::Passed) && checked);
        Ok(())
    }

    #[test]
    fn explained_refusal_is_unreached_without_a_working_team_check() -> io::Result<()> {
        const FIXTURE: &str = "AZAMI_E2E_UNREACHED_FIXTURE";
        if std::env::var_os(FIXTURE).is_some() {
            println!("UNREACHED early window was not seated: seat_identity_pending");
            return Ok(());
        }
        let output = Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "e2e::tests::explained_refusal_is_unreached_without_a_working_team_check",
                "--nocapture",
            ])
            .env(FIXTURE, "1")
            .output();
        let (result, checked) = report_scene(output, Duration::ZERO, "early window", &[], &mut [])?;
        assert!(matches!(result, SceneResult::Unreached(_)) && !checked);
        Ok(())
    }

    #[test]
    fn only_an_explained_skip_before_any_team_check_is_unexecuted() -> io::Result<()> {
        const TEXT: &str = "AZAMI_E2E_SKIP_TEXT";
        const STATUS: &str = "AZAMI_E2E_SKIP_STATUS";
        if let Ok(text) = std::env::var(TEXT) {
            println!("\n{text}");
            let status = std::env::var(STATUS)
                .ok()
                .and_then(|code| code.parse().ok());
            std::process::exit(status.unwrap_or_default());
        }
        let report = |text: &str, status: i32| {
            let output = Command::new(std::env::current_exe()?)
                .args([
                    "--exact",
                    "e2e::tests::only_an_explained_skip_before_any_team_check_is_unexecuted",
                    "--nocapture",
                ])
                .env(TEXT, text)
                .env(STATUS, status.to_string())
                .output();
            let context = "task/create | ordinary terminals | SQLite";
            report_scene(output, Duration::ZERO, context, &[], &mut [])
        };
        let skip = "SKIP task/create: the recipient cannot signal the boundary";
        let (result, checked) = report(skip, 77)?;
        assert!(!checked);
        assert!(matches!(
            result,
            SceneResult::Unreached(reason) if reason == "the recipient cannot signal the boundary"
        ));
        for (text, status) in [
            (format!("CHECK team_alive BEGIN\n{skip}"), 77),
            (format!("{skip}\nCHECK team_alive PASS"), 77),
            ("no explanation".into(), 77),
            ("SKIP task/create: ".into(), 77),
            ("SKIP task/read: another scene".into(), 77),
            (skip.into(), 1),
            (skip.into(), 0),
        ] {
            let (result, _) = report(&text, status)?;
            assert!(matches!(result, SceneResult::Failed), "{status}: {text}");
        }
        Ok(())
    }

    #[test]
    fn team_groups_use_registered_tools_in_both_modes() -> io::Result<()> {
        let a = Tool::parse(&["a", "a", "TEST_A", "Install A", "real,hold-turn"])?;
        let b = Tool::parse(&["b", "b", "TEST_B", "Install B", "real,defer-receipt"])?;
        let substitute = Tool::parse(&["b", "b", "TEST_B", "Install B", "defer-receipt"])?;
        let fixture = Tool::parse(&[
            "fixture",
            "fixture",
            "TEST_FIXTURE",
            "Offline fixture",
            "fixture-only",
        ])?;
        let candidates = [&a, &b, &fixture];
        let summarize = |agents: &[&Tool], plan, explicit| {
            groups(agents, |tool| tool, plan, explicit)
                .into_iter()
                .map(|[a, b]| format!("{}:{}", a.name, b.name))
                .collect::<Vec<_>>()
        };
        let defaults = Options::parse(std::iter::empty())?;
        for plan in &defaults.plans[..2] {
            assert_eq!(
                summarize(&candidates, plan, false),
                ["a:a", "b:b", "a:b", "b:a"]
            );
            assert_eq!(summarize(&[&a, &b], plan, true), ["a:b"]);
            assert_eq!(summarize(&[&b, &a], plan, true), ["b:a"]);
            assert_eq!(summarize(&[&b], plan, true), ["b:b"]);
        }
        assert_eq!(
            summarize(&candidates, &defaults.plans[2], false),
            ["a:b", "b:a"]
        );
        assert_eq!(
            summarize(&[&a, &substitute], &defaults.plans[1], false),
            ["a:a"]
        );
        assert!(summarize(&[&a, &substitute], &defaults.plans[1], true).is_empty());
        assert_eq!(
            summarize(&[&a, &fixture], &defaults.plans[0], true),
            ["a:fixture"]
        );
        assert!(summarize(&[&a, &fixture], &defaults.plans[1], true).is_empty());
        let quick = Options::parse(["--stage", "quick"].map(str::to_owned).into_iter())?;
        assert_eq!(summarize(&candidates, &quick.plans[0], false), ["a:b"]);
        Ok(())
    }

    #[test]
    fn scheduler_runs_repeated_scenes_up_to_the_requested_concurrency() -> io::Result<()> {
        let (started, changed) = (Mutex::new(0_usize), std::sync::Condvar::new());
        let mut seen = Vec::new();
        run_concurrently(
            [(0, 1), (0, 2), (1, 1), (1, 2)].into_iter(),
            2,
            |attempt| {
                let mut count = started.lock().unwrap();
                *count += 1;
                let target = count.next_multiple_of(2);
                changed.notify_all();
                let (_count, elapsed) = changed
                    .wait_timeout_while(count, HANG_GUARD, |count| *count < target)
                    .unwrap();
                (attempt, elapsed.timed_out())
            },
            |(attempt, timed_out)| {
                assert!(!timed_out, "the next scene did not start in parallel");
                seen.push(attempt);
                Ok(())
            },
        )?;
        seen.sort_unstable();
        assert_eq!(seen, [(0, 1), (0, 2), (1, 1), (1, 2)]);
        Ok(())
    }

    #[test]
    fn a_named_scene_that_never_runs_fails_with_its_reason() -> io::Result<()> {
        let tool = Tool::parse(&["only", "only", "TEST_ONLY", "Install it", ""])?;
        let installed = Installed {
            path: PathBuf::new(),
            version: String::new(),
        };
        let suite = Suite::Plain(PathBuf::new());
        let scenes = [Scenario {
            suite: &suite,
            name: "member/move".into(),
            events: Vec::new(),
            distinct: true,
            required_mode: None,
            sized: false,
            fixture: false,
            fixture_recipient: false,
            event_mode: EventMode::Always,
            unsupported: None,
        }];
        let plan = &Options::parse(std::iter::empty())?.plans[0];
        let hosts = BTreeMap::new();
        let members = counts::MEMBER_WINDOWS;
        let active = [(&tool, &installed)];
        let (_, planned, skipped, reasons) =
            prepare(&scenes, &hosts, None, &active, true, members, plan);
        assert!(planned.is_empty());
        assert_eq!(skipped, 1);
        let mut expected = vec!["the scene requires two different agents"];
        if cfg!(windows) {
            expected.insert(0, "no isolated Windows Server handoff was configured");
        }
        assert_eq!(reasons.iter().collect::<Vec<_>>(), expected);
        assert!(!named_scene_ran(Some("member/move"), 0, &reasons));
        assert!(named_scene_ran(Some("member/move"), 1, &reasons));
        assert!(named_scene_ran(Some("member"), 0, &reasons));
        assert!(named_scene_ran(None, 0, &reasons));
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
                .map(|plan| (plan.ledger.as_str(), plan.mode, plan.runs))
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
        let requested = parse(&["--stage", "quick", "--agents", "custom,another"])?;
        assert_eq!(requested.agents.as_deref().unwrap(), ["custom", "another"]);
        assert_eq!(parse(&["--real"])?.plans.len(), 1);
        assert_eq!(parse(&["--substitute"])?.plans.len(), 2);
        assert!(parse(&["--real", "--substitute"]).is_err());
        assert!(parse(&["--jobs", "0"]).is_err());
        assert_eq!(parse(&[])?.members, counts::MEMBER_WINDOWS);
        assert!(parse(&["--members", "1"]).is_err());
        assert!(parse(&["--stage", "quick", "--members", "3"]).is_err());
        assert_eq!(parse(&["--members", "3"])?.members, 3);
        assert_eq!(parse(&["--stage", "quick", "--jobs", "16"])?.jobs, 16);
        Ok(())
    }
}
