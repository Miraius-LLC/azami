use super::{Result, invalid};
use std::{
    fs,
    io::{BufRead as _, BufReader, Write as _},
    path::Path,
    process::{Command, Output, Stdio},
    sync::mpsc,
    time::Duration,
};

const LOCK: &str = "SELECT pg_advisory_xact_lock(1096433997, 1);";

fn psql() -> Command {
    let mut command = Command::new("psql");
    command
        .args(["-XAtq", "-v", "ON_ERROR_STOP=1"])
        .stdin(Stdio::piped());
    command
}

fn sql(schema: &str, body: &str) -> Result<Output> {
    let mut child = psql()
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    writeln!(
        child.stdin.take().unwrap(),
        "SET search_path TO {schema};\n{body}"
    )?;
    Ok(child.wait_with_output()?)
}

fn checked(schema: &str, body: &str) -> Result<String> {
    let output = sql(schema, body)?;
    if !output.status.success() {
        return Err(invalid(String::from_utf8_lossy(&output.stderr)));
    }
    String::from_utf8(output.stdout).map_err(|error| invalid(error.to_string()))
}

fn numbers(line: &str, separator: char) -> Result<Vec<f64>> {
    line.trim()
        .split(separator)
        .filter(|field| !field.is_empty())
        .map(|field| {
            field
                .parse()
                .map_err(|_| invalid(format!("invalid timestamp: {field}")))
        })
        .collect()
}

fn sample_row(label: &str, body: &str, start: f64, end: f64, samples: &[[f64; 3]]) -> String {
    let overlap: Vec<_> = samples
        .iter()
        .filter(|[first, _, last]| body.is_empty() || (*first < end && *last > start))
        .collect();
    let high = |column| {
        overlap
            .iter()
            .map(|sample| 1000.0 * (sample[column] - sample[0]))
            .reduce(f64::max)
            .map_or_else(|| "unobserved".into(), |value| format!("{value:.3}"))
    };
    let elapsed = 1000.0 * (end - start);
    format!(
        "{label}\t{elapsed:.3}\t{}\t{}\t{}",
        overlap.len(),
        high(2),
        high(1)
    )
}

fn timed(schema: &str, body: &str, label: &str) -> Result<()> {
    let (first, ready) = mpsc::sync_channel(1);
    std::thread::scope(|scope| -> Result<()> {
        let writer = scope.spawn(move || -> Result<_> {
            let mut child = psql().stderr(Stdio::piped()).spawn()?;
            writeln!(
                child.stdin.take().unwrap(),
                "SET search_path TO {schema};\n{PROBE}"
            )?;
            let mut samples = Vec::new();
            let mut first = Some(first);
            for row in BufReader::new(child.stderr.take().unwrap()).lines() {
                let row = row?;
                if let Some((_, times)) = row.split_once("NOTICE:  writer ") {
                    let sample = numbers(times, ' ')?;
                    let sample: [f64; 3] = sample
                        .try_into()
                        .map_err(|_| invalid("invalid writer sample"))?;
                    samples.push(sample);
                    if let Some(first) = first.take() {
                        let _ = first.send(());
                    }
                }
            }
            if !child.wait()?.success() {
                return Err(invalid("writer trial failed"));
            }
            Ok(samples)
        });
        ready
            .recv_timeout(Duration::from_secs(4))
            .map_err(|_| invalid("writer did not start"))?;
        let result = checked(
            schema,
            &format!(
                "SELECT extract(epoch FROM clock_timestamp()) AS started \\gset\n{body}\nSELECT :started, extract(epoch FROM clock_timestamp());"
            ),
        );
        let samples = writer
            .join()
            .map_err(|_| invalid("writer trial panicked"))??;
        let result = result?;
        let times = numbers(result.lines().last().unwrap_or_default(), '|')?;
        let [start, end] = times.as_slice() else {
            return Err(invalid("missing DDL timestamps"));
        };
        println!("{}", sample_row(label, body, *start, *end, &samples));
        Ok(())
    })
}

pub(super) fn run() -> Result<()> {
    if std::env::var("AZAMI_TEST_POSTGRES_DISPOSABLE").as_deref() != Ok("1") {
        return Err(invalid(
            "set AZAMI_TEST_POSTGRES_DISPOSABLE=1 for an isolated PostgreSQL instance",
        ));
    }
    let root = crate::workspace_root();
    let migration_dir = "packages/storage/migrations/postgres";
    let git = |args: &[&str]| -> Result<String> {
        let output = super::command_output(
            Command::new("git").current_dir(root).args(args),
            Duration::from_secs(10),
        )?;
        String::from_utf8(output).map_err(|error| invalid(error.to_string()))
    };
    let files = git(&["ls-tree", "-r", "--name-only", "a31f0daa", migration_dir])?;
    let mut baseline = String::new();
    for path in files.lines().filter(|path| path.ends_with(".sql")) {
        baseline.push_str(&git(&["show", &format!("a31f0daa:{path}")])?);
        baseline.push('\n');
    }
    let ddl = git(&[
        "show",
        &format!("b2b562b75:{migration_dir}/0019_direct_report_delivery.sql"),
    ])?;
    let seed = fs::read_to_string(root.join(Path::new(
        "docs/experiments/server/fixtures/direct-report-migration/seed.sql",
    )))?;
    println!("{}", checked("public", "SHOW server_version;")?.trim());
    for number in 1..=3 {
        let schema = format!("report_migration_trial_{number}");
        checked("public", &format!("CREATE SCHEMA {schema};"))?;
        let trial = (|| {
            checked(&schema, &baseline)?;
            checked(&schema, &seed)?;
            let old = checked(&schema, SNAPSHOT)?;
            if !old.starts_with("32000|") || !old.contains("\n80000|") {
                return Err(invalid("unexpected baseline row counts"));
            }
            let failed = sql(
                &schema,
                &format!("BEGIN; {LOCK} {ddl} SELECT * FROM absent_fixture; COMMIT;"),
            )?;
            if failed.status.success() || !String::from_utf8_lossy(&failed.stderr).contains("absent_fixture")
                || checked(&schema, SNAPSHOT)? != old
                || checked(&schema, "SELECT count(*) FROM information_schema.columns WHERE table_schema=current_schema() AND table_name='azami_direct_deliveries' AND column_name='event_sequence';")?.trim() != "0"
            {
                return Err(invalid("rollback changed the Ledger"));
            }
            if number <= 2 {
                timed(&schema, "", &format!("baseline-{number}"))?;
            }
            timed(
                &schema,
                &format!("BEGIN; {LOCK} {ddl} COMMIT;"),
                &format!("migration-{number}"),
            )?;
            if checked(&schema, SNAPSHOT)? != old
                || checked(&schema, "SELECT count(*) FROM azami_direct_deliveries WHERE event_sequence IS NOT NULL;")?.trim() != "0"
            {
                return Err(invalid("migration changed the legacy rows"));
            }
            timed(&schema, VALIDATE, &format!("validate-{number}"))
        })();
        let cleanup = checked("public", &format!("DROP SCHEMA {schema} CASCADE;"));
        trial?;
        cleanup?;
    }
    Ok(())
}

const SNAPSHOT: &str = r#"
SELECT count(*), md5(string_agg(row(d.delivery_id, d.kind, d.team_id, d.member_id,
    d.message_sequence, d.state, d.reason, d.outcome_ms, d.notice_body,
    d.offer_route, d.started_ms, d.input_unknown)::text, '' ORDER BY d.delivery_id))
FROM azami_direct_deliveries d;
SELECT count(*), md5(string_agg(e::text, '' ORDER BY sequence)) FROM azami_ledger_events e;
"#;

const PROBE: &str = r#"
DO $probe$
DECLARE started double precision; acquired double precision;
BEGIN
    FOR i IN 1..100 LOOP
        started := extract(epoch FROM clock_timestamp());
        PERFORM pg_advisory_xact_lock(1096433997, 1);
        acquired := extract(epoch FROM clock_timestamp());
        UPDATE azami_direct_deliveries SET state = state WHERE delivery_id = 'delivery-4';
        COMMIT;
        RAISE NOTICE 'writer % % %', started, acquired, extract(epoch FROM clock_timestamp());
        PERFORM pg_sleep(0.002);
    END LOOP;
END
$probe$;
"#;

const VALIDATE: &str = r#"
ALTER TABLE azami_direct_deliveries VALIDATE CONSTRAINT azami_direct_deliveries_body_check;
ALTER TABLE azami_direct_deliveries VALIDATE CONSTRAINT azami_direct_deliveries_event_fk;
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_summary_keeps_overlapping_writer_times() {
        let records = include_str!(
            "../../../docs/experiments/server/fixtures/direct-report-migration/samples.tsv"
        );
        let start = 1.0;
        let finish = 1.005224;
        // The old calculation counts a sample if it overlaps either SQL boundary.
        let samples = [
            [1.001, 1.003892, 1.004442],
            [1.1, 1.1001, 1.2],
            [-1.0, -0.9, -0.5],
        ];
        assert_eq!(
            sample_row("migration-1", "DDL", start, finish, &samples),
            records.lines().nth(2).unwrap()
        );
        assert_eq!(
            sample_row("empty", "DDL", 2.0, 2.5, &samples),
            "empty\t500.000\t0\tunobserved\tunobserved"
        );
    }
}
