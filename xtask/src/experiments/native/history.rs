use super::{
    Http, Process, load_average, log_to, output, poll, ports, random_hex, scratch, seconds,
};
use crate::experiments::{Result, digest, file_digest, invalid};
use std::{
    fs::{self, File, OpenOptions},
    io::Write as _,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

const LEGS: [(&str, &str); 6] = [
    ("A1", "A"),
    ("A2", "A"),
    ("A3", "A"),
    ("B1", "B"),
    ("B2", "B"),
    ("A4", "A"),
];

struct Cluster {
    tools: PathBuf,
    data: PathBuf,
    port: u16,
}

impl Cluster {
    fn start(tools: &Path, root: &Path) -> Result<Self> {
        let cluster = Self {
            tools: tools.canonicalize()?,
            data: root.join("pg"),
            port: ports()?.0,
        };
        let socket = root.join("socket");
        fs::create_dir(&socket)?;
        output(
            cluster
                .command("initdb")
                .args(["-D"])
                .arg(&cluster.data)
                .args(["-U", "postgres", "-A", "trust", "--no-locale", "-E", "UTF8"]),
            90,
        )?;
        output(
            cluster
                .command("pg_ctl")
                .arg("-D")
                .arg(&cluster.data)
                .arg("-l")
                .arg(root.join("pg.log"))
                .args([
                    "-w",
                    "-o",
                    &format!(
                        "-p {} -h 127.0.0.1 -k {} -F",
                        cluster.port,
                        socket.display()
                    ),
                    "start",
                ]),
            90,
        )?;
        Ok(cluster)
    }

    fn command(&self, name: &str) -> Command {
        Command::new(self.tools.join(name))
    }

    fn sql(&self, database: &str, statement: &str) -> Result<String> {
        let result = output(
            self.command("psql").args([
                "-X",
                "-qAt",
                "-v",
                "ON_ERROR_STOP=1",
                "-U",
                "postgres",
                "-h",
                "127.0.0.1",
                "-p",
                &self.port.to_string(),
                "-d",
                database,
                "-c",
                statement,
            ]),
            90,
        )?;
        Ok(result.trim().to_owned())
    }

    fn url(&self, database: &str) -> String {
        format!(
            "postgresql://postgres@127.0.0.1:{}/{database}?sslmode=disable",
            self.port
        )
    }
}

impl Drop for Cluster {
    fn drop(&mut self) {
        let _ = self
            .command("pg_ctl")
            .arg("-D")
            .arg(&self.data)
            .args(["-m", "fast", "-w", "stop"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

struct Server {
    process: Process,
    directory: PathBuf,
    api: u16,
    health: u16,
}

struct Sample {
    rss: u64,
    anonymous: u64,
    events: u64,
    spare: u64,
    chunks: u64,
}

impl Server {
    fn start(
        binary: &Path,
        directory: PathBuf,
        database: &str,
        token: &str,
        seed: bool,
        probe: Option<&Path>,
    ) -> Result<Self> {
        fs::create_dir(&directory)?;
        let (api, health) = ports()?;
        let config = directory.join("server.toml");
        fs::write(
            &config,
            format!(
                "listen = \"127.0.0.1:{api}\"\nhealth_port = {health}\ndatabase_url = \"{database}\"\nclient_token_sha256 = \"{}\"\n",
                digest(token.as_bytes())
            ),
        )?;
        let mut command = Command::new(binary);
        command
            .args(["server", "start", "--config"])
            .arg(config)
            .current_dir(&directory)
            .env_clear()
            .envs(
                std::env::vars_os().filter(|(key, _)| !key.to_string_lossy().starts_with("AZAMI_")),
            )
            .env("TOKIO_WORKER_THREADS", "2")
            .env("XDG_CONFIG_HOME", &directory)
            .env("XDG_DATA_HOME", &directory)
            .env("XDG_STATE_HOME", &directory);
        if seed {
            command.env("AZAMI_MEMORY_PROBE_SEED", "1");
        } else {
            command.env("AZAMI_MEMORY_PROBE_DIR", &directory);
        }
        if let Some(probe) = probe {
            command
                .env("LD_PRELOAD", probe)
                .env("AZAMI_HISTORY_ALLOCATOR_PROBE", "1");
        }
        log_to(&mut command, &directory.join("server.log"))?;
        Ok(Self {
            process: Process::start(&mut command)?,
            directory,
            api,
            health,
        })
    }

    fn ready(&mut self) -> Result<()> {
        poll("Server ready", 45, || {
            if self.process.0.try_wait()?.is_some() {
                return Err(invalid(
                    "Server exited before readiness; see the disposable fixture log",
                ));
            }
            Ok(Http::connect(self.health, seconds(3))
                .ok()
                .and_then(|mut http| http.request("GET", "/readyz", &[], b"").ok())
                .filter(|response| response.status == 200)
                .map(|_| ()))
        })
    }

    fn sample(&self, phase: &str) -> Result<Sample> {
        let request = self.directory.join("storage.request");
        let temporary = request.with_extension("new");
        fs::write(&temporary, format!("{phase}\n"))?;
        fs::rename(temporary, request)?;
        let [events, spare, chunks] = poll("storage sample", 10, || {
            let Ok(line) = fs::read_to_string(self.directory.join("storage.tsv")) else {
                return Ok(None);
            };
            let mut fields = line.trim().split('\t');
            if fields.next() != Some(phase) {
                return Ok(None);
            }
            let values = fields.map(integer).collect::<Result<Vec<_>>>()?;
            values
                .try_into()
                .map(Some)
                .map_err(|_| invalid("invalid storage sample"))
        })?;
        let memory = fs::read_to_string(format!("/proc/{}/smaps_rollup", self.process.id()))?;
        let get = |name| {
            memory
                .lines()
                .find_map(|line| line.strip_prefix(name))
                .and_then(|tail| tail.split_whitespace().next())
                .ok_or_else(|| invalid("missing process memory statistic"))
                .and_then(integer)
        };
        Ok(Sample {
            rss: get("Rss:")?,
            anonymous: get("Anonymous:")?,
            events,
            spare,
            chunks,
        })
    }
}

fn integer(input: &str) -> Result<u64> {
    input
        .parse()
        .map_err(|_| invalid(format!("invalid sample integer: {input}")))
}

fn read_team(http: &mut Http, team: u8, token: &str) -> Result<(f64, String)> {
    let id = format!("run:memory-{team}");
    let mut wire = vec![
        10,
        u8::try_from(id.len()).expect("synthetic Team ID is short"),
    ];
    wire.extend(id.bytes());
    let authorization = format!("Bearer {token}");
    let start = Instant::now();
    let response = http.request(
        "POST",
        "/azami.v1.FormationService/ReadRunStatus",
        &[
            ("content-type", "application/proto"),
            ("connect-protocol-version", "1"),
            ("authorization", &authorization),
        ],
        &wire,
    )?;
    let elapsed = start.elapsed().as_secs_f64() * 1000.0;
    if response.status != 200 || !response.body.starts_with(&wire) {
        return Err(invalid(format!(
            "unexpected synthetic Team response: HTTP {}",
            response.status
        )));
    }
    Ok((elapsed, digest(&response.body)))
}

fn seed(pg: &Cluster, binary: &Path, root: &Path, token: &str) -> Result<()> {
    pg.sql("postgres", "CREATE DATABASE seed")?;
    let mut server = Server::start(
        binary,
        root.join("seed"),
        &pg.url("seed"),
        token,
        true,
        None,
    )?;
    if !server.process.wait(90)?.success() {
        return Err(invalid("seed process failed"));
    }
    Ok(())
}

fn utc() -> Result<String> {
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| invalid(error.to_string()))?;
    let stamp = output(
        Command::new("date").args([
            "-u",
            "-d",
            &format!("@{}", time.as_secs()),
            "+%Y-%m-%dT%H:%M:%S",
        ]),
        2,
    )?;
    Ok(format!(
        "{}.{:03}+00:00",
        stamp.trim(),
        time.subsec_millis()
    ))
}

fn tsv(directory: &Path, name: &str, header: &str) -> Result<File> {
    let mut file = OpenOptions::new()
        .append(true)
        .create(true)
        .open(directory.join(format!("{name}.tsv")))?;
    if file.metadata()?.len() == 0 {
        writeln!(file, "{}", header.replace(' ', "\t"))?;
    }
    Ok(file)
}

fn summarize(warm: &mut [f64]) -> (f64, f64) {
    warm.sort_by(f64::total_cmp);
    let middle = warm.len() / 2;
    let median = if warm.len().is_multiple_of(2) {
        (warm[middle - 1] + warm[middle]) / 2.0
    } else {
        warm[middle]
    };
    (median, warm[(95 * warm.len()).div_ceil(100) - 1])
}

fn append(pg: &Cluster, db: &str, offset: u64, count: u64) -> Result<()> {
    pg.sql(db,&format!(r#"
        INSERT INTO azami_ledger_events (event_id, run_id, event_type, schema_version, occurred_at, transition)
        SELECT 'run:memory-0-appended-' || n, source.run_id, source.event_type,
               source.schema_version, source.occurred_at, source.transition
        FROM azami_ledger_events source CROSS JOIN generate_series({offset}, {}) n
        WHERE source.event_id = 'run:memory-0-sample-1'
    "#,offset+count-1))?;
    Ok(())
}

struct Leg<'a> {
    label: &'a str,
    variant: &'a str,
    binary: &'a Path,
}

fn measure_leg(
    pg: &Cluster,
    directory: &Path,
    root: &Path,
    leg: Leg<'_>,
    token: &str,
) -> Result<String> {
    let Leg {
        label,
        variant,
        binary,
    } = leg;
    let db = format!("probe_{}", label.to_ascii_lowercase());
    pg.sql("postgres", &format!("CREATE DATABASE {db} TEMPLATE seed"))?;
    let started = utc()?;
    let mut server = Server::start(binary, root.join(&db), &pg.url(&db), token, false, None)?;
    server.ready()?;
    let initial = server.sample("startup")?;
    let mut http = Http::connect(server.api, seconds(20))?;
    let mut reads = Vec::new();
    let mut capacities = Vec::new();
    let mut hashes = String::new();
    let mut warm = Vec::new();
    let mut first_ms = 0.0;
    for wave in 0..3 {
        for team in 0..9 {
            let (elapsed, hash) = read_team(&mut http, team, token)?;
            let phase = if wave == 0 { "cold" } else { "warm" };
            reads.push(format!(
                "{label}\t{variant}\t{phase}\t{wave}\t{team}\t{elapsed:.6}\t{hash}"
            ));
            hashes.push_str(&hash);
            if wave == 0 && team == 0 {
                first_ms = elapsed;
            }
            if wave != 0 {
                warm.push(elapsed);
            }
        }
    }
    let warmed = server.sample("warm")?;
    if initial.events != 0 || warmed.events != 80000 {
        return Err(invalid("unexpected cold/warm Event counts"));
    }
    let capacity_row = |count, row: &Sample| {
        format!(
            "{label}\t{variant}\t{count}\t{}\t{}\t{}\t{}\t{}",
            row.rss, row.anonymous, row.events, row.spare, row.chunks
        )
    };
    capacities.push(capacity_row(0, &warmed));
    let mut appended = 0;
    for step in 0..33 {
        let count = if step == 0 { 2 } else { 1 };
        append(pg, &db, appended + 1, count)?;
        appended += count;
        let (elapsed, hash) = read_team(&mut http, 0, token)?;
        let row = server.sample(&format!("append_{appended}"))?;
        if row.events != 80000 + appended {
            return Err(invalid(format!(
                "inexact cached Event count after {appended} appends"
            )));
        }
        capacities.push(capacity_row(appended, &row));
        reads.push(format!(
            "{label}\t{variant}\tappend\t{appended}\t0\t{elapsed:.6}\t{hash}"
        ));
        hashes.push_str(&hash);
    }
    let durable = integer(&pg.sql(&db, "SELECT count(*) FROM azami_ledger_events")?)?;
    if durable != 80000 + appended {
        return Err(invalid("unexpected persisted Event count"));
    }
    let fingerprint = digest(hashes.as_bytes());
    let (p50, p95) = summarize(&mut warm);
    let ended = utc()?;
    let load = load_average()?[0];
    let mut runs = tsv(
        directory,
        "runs",
        "leg variant start_utc end_utc load1 startup_rss_kib startup_anon_kib warm_rss_kib warm_anon_kib warm_events warm_unused_b final_events first_ms warm_p50_ms warm_p95_ms responses_sha256",
    )?;
    writeln!(
        runs,
        "{label}\t{variant}\t{started}\t{ended}\t{load:.3}\t{}\t{}\t{}\t{}\t{}\t{}\t{durable}\t{first_ms:.6}\t{p50:.6}\t{p95:.6}\t{fingerprint}",
        initial.rss, initial.anonymous, warmed.rss, warmed.anonymous, warmed.events, warmed.spare
    )?;
    let mut file = tsv(
        directory,
        "reads",
        "leg variant phase wave_or_append team elapsed_ms responses_sha256",
    )?;
    for row in reads {
        writeln!(file, "{row}")?;
    }
    let mut file = tsv(
        directory,
        "append",
        "leg variant appended rss_kib anon_kib events unused_event_slots_b chunks",
    )?;
    for row in capacities {
        writeln!(file, "{row}")?;
    }
    println!(
        "{label}: {} warm Events, {durable} after append",
        warmed.events
    );
    Ok(fingerprint)
}

pub(super) fn capacity(
    pg: &str,
    baseline: &str,
    candidate: &str,
    directory: &str,
    legs: &str,
) -> Result<()> {
    if !cfg!(target_os = "linux") {
        return Err(invalid("the capacity trial requires Linux"));
    }
    let baseline = Path::new(baseline).canonicalize()?;
    let candidate = std::path::absolute(candidate)?;
    let directory = Path::new(directory);
    fs::create_dir_all(directory)?;
    let root = scratch("/var/tmp", "azami-hist-")?;
    let pg = Cluster::start(pg.as_ref(), root.path())?;
    let token = random_hex::<32>()?;
    seed(&pg, &baseline, root.path(), &token)?;
    if pg.sql("seed", "SELECT count(*) FROM azami_ledger_events")? != "80000" {
        return Err(invalid("incorrect initial Event count"));
    }
    let mut expected = None;
    for (label, variant) in LEGS
        .into_iter()
        .filter(|(label, _)| legs.split(',').any(|leg| leg == *label))
    {
        let mut conditions = tsv(directory, "conditions", "field value")?;
        if conditions.metadata()?.len() == 12 {
            for (tag, binary) in [("A", &baseline), ("B", &candidate)] {
                if binary.exists() {
                    writeln!(
                        conditions,
                        "{tag}_binary_sha256\t{}",
                        file_digest(binary)?.1
                    )?;
                }
            }
            writeln!(
                conditions,
                "PostgreSQL\t{}",
                pg.sql("seed", "SHOW server_version")?
            )?;
            let cpus = fs::read_to_string("/proc/stat")?
                .lines()
                .filter(|line| {
                    line.starts_with("cpu")
                        && line.as_bytes().get(3).is_some_and(u8::is_ascii_digit)
                })
                .count();
            writeln!(conditions, "logical_cpus\t{cpus}")?;
            let allocator = output(Command::new("ldd").arg("--version"), 5)?;
            writeln!(
                conditions,
                "allocator\t{}",
                allocator.lines().next().unwrap_or_default()
            )?;
        }
        let binary = if variant == "A" {
            &baseline
        } else {
            &candidate
        };
        let result = measure_leg(
            &pg,
            directory,
            root.path(),
            Leg {
                label,
                variant,
                binary,
            },
            &token,
        )?;
        if expected.as_ref().is_some_and(|prior| prior != &result) {
            return Err(invalid("response digest changed between legs"));
        }
        expected = Some(result);
    }
    Ok(())
}

const WEIGHT_FIELDS: [&str; 13] = [
    "event_id",
    "run_id",
    "assignment_id",
    "event_type",
    "actor_member_id",
    "actor_role_id",
    "actor_session_id",
    "node_id",
    "command_id",
    "causation_id",
    "transition",
    "actor_kind",
    "actor_operator_id",
];

fn allocations(directory: &Path) -> Result<u64> {
    let path = directory.join("allocator.xml");
    if path.exists() {
        fs::remove_file(&path)?;
    }
    File::create(directory.join("allocator.request"))?;
    let xml = poll("allocator sample", 10, || {
        Ok(fs::read_to_string(&path)
            .ok()
            .filter(|xml| xml.contains("</malloc>")))
    })?;
    live_allocations(&xml)
}

fn live_allocations(xml: &str) -> Result<u64> {
    let mut inside_heap = false;
    let mut values = std::collections::BTreeMap::new();
    for tag in xml.split('<') {
        if tag.starts_with("heap ") {
            inside_heap = true;
        }
        if tag.starts_with("/heap>") {
            inside_heap = false;
        }
        if inside_heap {
            continue;
        }
        if (tag.starts_with("total ") || tag.starts_with("system "))
            && let Some(ty) = tag
                .split_once("type=\"")
                .and_then(|(_, tail)| tail.split('"').next())
            && let Some(size) = tag
                .split_once("size=\"")
                .and_then(|(_, tail)| tail.split('"').next())
        {
            values.insert(ty, integer(size)?);
        }
    }
    let value = |name| {
        values
            .get(name)
            .copied()
            .ok_or_else(|| invalid(format!("missing allocator field {name}")))
    };
    Ok(
        value("current")? - value("rest")? - values.get("fast").copied().unwrap_or(0)
            + value("mmap")?,
    )
}

pub(super) fn weight(pg: &str, binary: &str, probe: &str) -> Result<()> {
    if !cfg!(target_os = "linux") {
        return Err(invalid("the history weight trial requires Linux"));
    }
    let binary = Path::new(binary).canonicalize()?;
    let probe = Path::new(probe).canonicalize()?;
    let root = scratch("/var/tmp", "azami-history-weight-")?;
    let cluster = Cluster::start(pg.as_ref(), root.path())?;
    let token = random_hex::<32>()?;
    seed(&cluster, &binary, root.path(), &token)?;
    println!("# release_binary_sha256={}", file_digest(&binary)?.1);
    println!("# postgres={}", cluster.sql("seed", "SHOW server_version")?);
    println!(
        "# allocator={}",
        output(Command::new("getconf").arg("GNU_LIBC_VERSION"), 5)?.trim()
    );
    println!(
        "case\trows\tencoded_bytes\tstartup_live_bytes\twarm_live_bytes\tdelta_live_bytes\tstartup_rss_kib\tstartup_anon_kib\twarm_rss_kib\twarm_anon_kib\tload1"
    );
    let weight_sql = WEIGHT_FIELDS
        .map(|field| format!("coalesce(octet_length({field}),0)"))
        .join(" + ");
    for name in ["short", "wide", "mixed", "legacy"] {
        cluster.sql("postgres", &format!("CREATE DATABASE {name} TEMPLATE seed"))?;
        if name == "wide" {
            cluster.sql(name,"UPDATE azami_ledger_events SET actor_session_id=repeat('x',600) WHERE event_type='message_recorded' AND run_id='run:memory-0'")?;
        }
        if name == "mixed" || name == "legacy" {
            cluster.sql(name,"UPDATE azami_ledger_events SET actor_session_id=repeat('x',360) WHERE event_type='message_recorded' AND run_id='run:memory-0'")?;
            let steps = if name == "legacy" { 9 } else { 4 };
            cluster.sql(
                name,
                &MIXED
                    .replace("{steps}", &steps.to_string())
                    .replace("{limit}", &(24000 / steps * steps).to_string()),
            )?;
        }
        let mut server = Server::start(
            &binary,
            root.path().join(name),
            &cluster.url(name),
            &token,
            false,
            Some(&probe),
        )?;
        server.ready()?;
        let before = server.sample("startup")?;
        let initial = allocations(&server.directory)?;
        let mut http = Http::connect(server.api, seconds(35))?;
        let teams = if name == "short" { 9 } else { 1 };
        for team in 0..teams {
            read_team(&mut http, team, &token)?;
        }
        let after = server.sample("warm")?;
        let live = allocations(&server.directory)?;
        let filter = if teams == 1 {
            "WHERE run_id = 'run:memory-0'"
        } else {
            ""
        };
        let totals = cluster.sql(
            name,
            &format!("SELECT count(*), sum({weight_sql}) FROM azami_ledger_events {filter}"),
        )?;
        let (count, encoded) = totals
            .split_once('|')
            .ok_or_else(|| invalid("invalid Event weight totals"))?;
        if integer(count)? != after.events || before.events != 0 || after.spare != 0 {
            return Err(invalid("unexpected cache state"));
        }
        let delta = i128::from(live) - i128::from(initial);
        println!(
            "{name}\t{count}\t{encoded}\t{initial}\t{live}\t{delta}\t{}\t{}\t{}\t{}\t{:.3}",
            before.rss,
            before.anonymous,
            after.rss,
            after.anonymous,
            load_average()?[0]
        );
    }
    Ok(())
}

const MIXED: &str = r#"WITH shaped AS (
          SELECT sequence, row_number() OVER (ORDER BY sequence) - 1 AS index
          FROM azami_ledger_events
          WHERE run_id = 'run:memory-0' AND event_type = 'message_recorded'
        ), named AS (
          SELECT sequence, index % {steps} AS step,
                 'task:probe-' || (index / {steps}) AS task,
                 'delivery:probe-' || (index / {steps}) AS delivery

          FROM shaped WHERE index < {limit}
        ), transitions AS (
          SELECT sequence, task, delivery, step,
              CASE step
              WHEN 0 THEN jsonb_build_object('issue_assignment',jsonb_build_object(
                'by','member-0','assignment',jsonb_build_object(
                  'id',task,'member','member-0','summary', repeat('task summary ', 12),
                  'touching', jsonb_build_array('docs/experiment.md','src/fixture.rs'),
                  'acceptance', jsonb_build_array('verify the synthetic fixture',repeat('accept ',20)))))
              WHEN 1 THEN CASE WHEN {steps}=4 THEN
                jsonb_build_object('acknowledge_assignment',
                  jsonb_build_object('by','member-0','assignment',task))
                ELSE jsonb_build_object('delivery_registered', jsonb_build_object(
                  'delivery_id',delivery,'assignment_id',task,'destination',jsonb_build_object(
                    'node_id','memory-node','pane_id','pane-0','session_id','session-0')))
                END
              WHEN 2 THEN CASE WHEN {steps}=4 THEN
                jsonb_build_object('record_report',jsonb_build_object(
                  'assignment',task,'report',jsonb_build_object(
                    'id','report:' || task,'kind','result','by','member-0')))
                ELSE jsonb_build_object('delivery_offer_reserved',
                  jsonb_build_object('delivery',delivery,'generation','probe'))
                END
              WHEN 3 THEN CASE WHEN {steps}=4 THEN
                jsonb_build_object('close_assignment',jsonb_build_object('by','member-0','assignment',task))
                ELSE jsonb_build_object('delivery_session_bound',jsonb_build_object(
                  'delivery_id',delivery,'evidence',jsonb_build_object(
                    'session_id','session-0','token_digest',to_jsonb(array_fill(0,ARRAY[32])))))
                END
              WHEN 4 THEN jsonb_build_object('delivery_input_admitted',jsonb_build_object(
                'delivery_id',delivery,'generation','probe','expected_session_id','session-0',
                'bind_event_id','bind-probe','abandon_after_ms',100000))
              WHEN 5 THEN jsonb_build_object('delivery_receipt_recorded',jsonb_build_object(
                'delivery_id',delivery,'stage','received','source','worker'))
              WHEN 6 THEN jsonb_build_object('delivery_receipt_recorded',jsonb_build_object(
                'delivery_id',delivery,'stage','turn_started','source','agent_hook',
                'hook_evidence',jsonb_build_object(
                  'session_id','session-0','token_digest',to_jsonb(array_fill(0,ARRAY[32])))))
              WHEN 7 THEN jsonb_build_object('record_report',jsonb_build_object(
                'assignment',task,'report',jsonb_build_object(
                  'id','report:' || task,'kind','result','by','member-0')))
              ELSE jsonb_build_object('close_assignment',jsonb_build_object('by','member-0','assignment',task))
              END AS payload
          FROM named
        )
        UPDATE azami_ledger_events event
        SET assignment_id = CASE WHEN {steps}=4 OR step IN (0,1,7,8)
                                 THEN transitions.task END,
            event_id = CASE WHEN {steps}=9 AND step=1 THEN transitions.delivery ELSE event.event_id END,
            node_id = CASE WHEN {steps}=9 AND step BETWEEN 1 AND 6 THEN 'memory-node' END,
            event_type = (CASE WHEN {steps}=4 THEN
              ARRAY['assignment_issued','assignment_acknowledged','assignment_reported','assignment_closed']
              ELSE ARRAY['assignment_issued','delivery_registered','delivery_offer_reserved',
                'delivery_session_bound','delivery_input_admitted','delivery_receipt_recorded',
                'delivery_receipt_recorded','assignment_reported','assignment_closed']
              END)[step+1],
            transition = CAST(payload AS text), schema_version = 1
        FROM transitions WHERE event.sequence = transitions.sequence;
    "#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_summary_matches_recorded_latency_and_response_fingerprints() {
        let runs =
            include_str!("../../../../docs/experiments/server/exact-history-capacity/aa/runs.tsv");
        let reads =
            include_str!("../../../../docs/experiments/server/exact-history-capacity/aa/reads.tsv");
        for run in runs.lines().skip(1) {
            let run: Vec<_> = run.split('\t').collect();
            let rows: Vec<Vec<_>> = reads
                .lines()
                .skip(1)
                .map(|row| row.split('\t').collect::<Vec<_>>())
                .filter(|row| row[0] == run[0])
                .collect();
            let mut warm: Vec<_> = rows
                .iter()
                .filter(|row| row[2] == "warm")
                .map(|row| row[5].parse::<f64>().unwrap())
                .collect();
            let (median, p95) = summarize(&mut warm);
            assert!((median - run[13].parse::<f64>().unwrap()).abs() < 1e-6);
            assert!((p95 - run[14].parse::<f64>().unwrap()).abs() < 1e-6);
            let hashes: String = rows.iter().map(|row| row[6]).collect();
            assert_eq!(digest(hashes.as_bytes()), run[15]);
            assert_eq!(rows[0][5], run[12]);
        }
    }

    #[test]
    fn history_weight_counts_global_allocator_fields_only() {
        let xml = r#"<malloc version="1"><heap nr="0"><total type="rest" count="1" size="400"/><system type="current" size="600"/></heap>
            <total type="fast" count="2" size="20"/><total type="rest" count="3" size="100"/>
            <total type="mmap" count="1" size="200"/><system type="current" size="600"/></malloc>"#;
        assert_eq!(live_allocations(xml).unwrap(), 680);
        let records =
            include_str!("../../../../docs/experiments/server/history-weight/complete.tsv");
        for row in records.lines().filter(|row| !row.starts_with('#')).skip(1) {
            let fields: Vec<_> = row.split('\t').collect();
            let before = integer(fields[3]).unwrap();
            let warm = integer(fields[4]).unwrap();
            assert_eq!(
                (i128::from(warm) - i128::from(before)).to_string(),
                fields[5]
            );
        }
    }
}
