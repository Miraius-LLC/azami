"""Measure direct Report DDL and concurrent writes on disposable PostgreSQL 19."""
import os
from pathlib import Path
import subprocess
import threading

ROOT = Path(__file__).resolve().parents[5]
MIGRATIONS = ROOT / "packages/storage/migrations/postgres"
PSQL = ["psql", "-XAtq", "-v", "ON_ERROR_STOP=1"]
LOCK = "SELECT pg_advisory_xact_lock(1096433997, 1);"
DDL = (MIGRATIONS / "0019_direct_report_delivery.sql").read_text()
SEED = Path(__file__).with_name("seed.sql").read_text()
SNAPSHOT = """
SELECT count(*), md5(string_agg(row(d.delivery_id, d.kind, d.team_id, d.member_id,
    d.message_sequence, d.state, d.reason, d.outcome_ms, d.notice_body,
    d.offer_route, d.started_ms, d.input_unknown)::text, '' ORDER BY d.delivery_id))
FROM azami_direct_deliveries d;
SELECT count(*), md5(string_agg(e::text, '' ORDER BY sequence)) FROM azami_ledger_events e;
"""
PROBE = """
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
"""
VALIDATE = """
ALTER TABLE azami_direct_deliveries VALIDATE CONSTRAINT azami_direct_deliveries_body_check;
ALTER TABLE azami_direct_deliveries VALIDATE CONSTRAINT azami_direct_deliveries_event_fk;
"""


def sql(schema, body, *, check=True):
    return subprocess.run(
        PSQL,
        input=f"SET search_path TO {schema};\n{body}",
        capture_output=True,
        text=True,
        check=check,
    )


def timed(schema, body, label):
    samples = []
    ready = threading.Event()
    def writer():
        with subprocess.Popen(PSQL, stdin=subprocess.PIPE, stderr=subprocess.PIPE, text=True) as proc:
            proc.stdin.write(f"SET search_path TO {schema};\n{PROBE}")
            proc.stdin.close()
            for row in proc.stderr:
                if "NOTICE:  writer " in row:
                    samples.append(tuple(map(float, row.split()[-3:])))
                    ready.set()
            assert proc.wait() == 0

    thread = threading.Thread(target=writer)
    thread.start()
    assert ready.wait(4)
    result = sql(schema, f"""
        SELECT extract(epoch FROM clock_timestamp()) AS started \\gset
        {body}
        SELECT :started, extract(epoch FROM clock_timestamp());
    """)
    thread.join()
    start, end = map(float, result.stdout.splitlines()[-1].split("|"))
    overlap = [(a, lock, b) for a, lock, b in samples if a < end and b > start] if body else samples
    high = f"{max(1000 * (b - a) for a, _, b in overlap):.3f}" if overlap else "unobserved"
    lock = f"{max(1000 * (c - a) for a, c, _ in overlap):.3f}" if overlap else "unobserved"
    print(f"{label}\t{1000 * (end - start):.3f}\t{len(overlap)}\t{high}\t{lock}", flush=True)


def main():
    assert os.environ.get("AZAMI_TEST_POSTGRES_DISPOSABLE") == "1"
    print(sql("public", "SHOW server_version;").stdout.strip())
    for number in range(1, 4):
        schema = f"report_migration_trial_{number}"
        sql("public", f"CREATE SCHEMA {schema};")
        try:
            sql(schema, "\n".join(
                path.read_text() for path in sorted(MIGRATIONS.glob("*.sql"))
                if path.name < "0019"
            ))
            sql(schema, SEED)
            old = sql(schema, SNAPSHOT).stdout
            assert old.startswith("32000|") and "\n80000|" in old
            rolled_back = sql(schema, f"BEGIN; {LOCK} {DDL} SELECT * FROM absent_fixture; COMMIT;", check=False)
            assert rolled_back.returncode and 'absent_fixture' in rolled_back.stderr
            assert sql(schema, SNAPSHOT).stdout == old
            assert sql(schema, """SELECT count(*) FROM information_schema.columns
                WHERE table_schema=current_schema() AND table_name='azami_direct_deliveries'
                AND column_name='event_sequence';""").stdout.strip() == "0"
            if number <= 2:
                timed(schema, "", f"baseline-{number}")
            timed(schema, f"BEGIN; {LOCK} {DDL} COMMIT;", f"migration-{number}")
            assert sql(schema, SNAPSHOT).stdout == old
            assert sql(schema, """SELECT count(*) FROM azami_direct_deliveries
                WHERE event_sequence IS NOT NULL;""").stdout.strip() == "0"
            timed(schema, VALIDATE, f"validate-{number}")
        finally:
            sql("public", f"DROP SCHEMA {schema} CASCADE;")


if __name__ == "__main__":
    main()
