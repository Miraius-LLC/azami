#!/usr/bin/env python3
"""Compare disposable release Server processes against cloned PostgreSQL databases."""
import argparse
from contextlib import closing
import csv
import datetime
import hashlib
import http.client
import json
import math
import os
from pathlib import Path
import secrets
import socket
import statistics
import subprocess
import tempfile
import time

LEGS = (
    ("A1", "A"), ("A2", "A"),
    ("A3", "A"), ("B1", "B"),
    ("B2", "B"), ("A4", "A"),
)
TOKEN = secrets.token_hex(32)
NEUTRAL_ENV = {key: value for key, value in os.environ.items() if not key.startswith("AZAMI_")}


def port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def instant():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="milliseconds")


def wait_for(check, seconds):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        try:
            value = check()
        except (OSError, http.client.HTTPException):
            value = None
        if value is not None:
            return value
        time.sleep(0.025)
    raise TimeoutError(f"fixture timed out after {seconds}s")


def stop(child):
    if child.poll() is None:
        child.terminate()
        try:
            child.wait(timeout=10)
        except subprocess.TimeoutExpired:
            child.kill()
            child.wait()


class Cluster:
    def __init__(self, tools, root):
        self.tools = tools
        self.root = root
        self.port = port()
        self.data = root / "pg"
        self.socket = root / "socket"
        self.socket.mkdir()

    def pg(self, tool, *args, **kwargs):
        return subprocess.run([self.tools / tool, *args], check=True, text=True, **kwargs)

    def start(self):
        self.pg("initdb", "-D", self.data, "-U", "postgres", "-A", "trust",
                "--no-locale", "-E", "UTF8", stdout=subprocess.DEVNULL)
        self.pg(
            "pg_ctl", "-D", self.data, "-l", self.root / "pg.log", "-w",
            "-o", f"-p {self.port} -h 127.0.0.1 -k {self.socket} -F", "start",
            stdout=subprocess.DEVNULL,
        )

    def stop(self):
        subprocess.run(
            [self.tools / "pg_ctl", "-D", self.data, "-m", "fast", "-w", "stop"],
            check=False, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        )

    def sql(self, database, statement):
        return self.pg(
            "psql", "-X", "-qAt", "-v", "ON_ERROR_STOP=1", "-U", "postgres",
            "-h", "127.0.0.1", "-p", str(self.port), "-d", database, "-c", statement,
            stdout=subprocess.PIPE,
        ).stdout.strip()

    def url(self, database):
        return f"postgresql://postgres@127.0.0.1:{self.port}/{database}?sslmode=disable"


class Server:
    def __init__(self, binary, root, database, seed=False):
        self.directory = root
        root.mkdir()
        self.api = port()
        self.health = port()
        while self.api == self.health:
            self.health = port()
        config = root / "server.toml"
        token_digest = hashlib.sha256(TOKEN.encode()).hexdigest()
        config.write_text(
            f'listen = "127.0.0.1:{self.api}"\nhealth_port = {self.health}\n'
            f'database_url = "{database}"\nclient_token_sha256 = "{token_digest}"\n'
        )
        overlay = {"AZAMI_MEMORY_PROBE_SEED": "1"} if seed else {"AZAMI_MEMORY_PROBE_DIR": str(root)}
        env = {**NEUTRAL_ENV, **overlay, "TOKIO_WORKER_THREADS": "2", "XDG_CONFIG_HOME": str(root),
               "XDG_DATA_HOME": str(root), "XDG_STATE_HOME": str(root)}
        with (root / "server.log").open("wb") as log:
            self.child = subprocess.Popen(
                [binary, "server", "start", "--config", config],
                cwd=root, env=env, stdout=log, stderr=log,
            )

    def ready(self):
        if self.child.poll() is not None:
            raise RuntimeError("Server exited before readiness; see the disposable fixture log")
        with closing(http.client.HTTPConnection("127.0.0.1", self.health, timeout=3)) as connection:
            connection.request("GET", "/readyz")
            response = connection.getresponse()
            response.read()
            return True if response.status == 200 else None

    def sample(self, phase):
        request = self.directory / "storage.request"
        temporary = request.with_suffix(".new")
        temporary.write_text(phase + "\n")
        temporary.replace(request)

        def state():
            fields = (self.directory / "storage.tsv").read_text().strip().split("\t")
            return list(map(int, fields[1:])) if fields[0] == phase else None

        events, unused, chunks = wait_for(state, 10)
        fields = (Path("/proc") / str(self.child.pid) / "smaps_rollup").read_text().splitlines()
        memory = {key: int(value.split()[0]) for line in fields if ":" in line
                  for key, value in [line.split(":", 1)]}
        return memory["Rss"], memory["Anonymous"], events, unused, chunks

    def stop(self):
        stop(self.child)


def read_team(connection, team):
    team_id = f"run:memory-{team}".encode()
    wire = bytes((0x0A, len(team_id))) + team_id
    headers = {
        "content-type": "application/proto", "connect-protocol-version": "1",
        "authorization": "Bearer " + TOKEN,
    }
    start = time.monotonic_ns()
    connection.request("POST", "/azami.v1.FormationService/ReadRunStatus", wire, headers)
    res = connection.getresponse()
    data = res.read()
    duration = (time.monotonic_ns() - start) / 1e6
    if res.status != 200:
        try:
            code = json.loads(data).get("code", "unknown")
        except (ValueError, AttributeError):
            code = "non_json_error"
        raise RuntimeError(f"read failed: HTTP {res.status} {code}")
    if not data.startswith(wire):
        raise RuntimeError("unexpected synthetic Team")
    return duration, hashlib.sha256(data).hexdigest()


def write_events(pg, database, offset, count):
    pg.sql(database, f"""
        INSERT INTO azami_ledger_events
            (event_id, run_id, event_type, schema_version, occurred_at, transition)
        SELECT 'run:memory-0-appended-' || n, source.run_id, source.event_type,
               source.schema_version, source.occurred_at, source.transition
        FROM azami_ledger_events source CROSS JOIN generate_series({offset}, {offset+count-1}) n
        WHERE source.event_id = 'run:memory-0-sample-1'
    """)


def run_leg(pg, output, fixture_root, label, mode, binary):
    db = "probe_" + label.lower()
    pg.sql("postgres", f"CREATE DATABASE {db} TEMPLATE seed")
    started = instant()
    server = Server(binary, fixture_root / db, pg.url(db))
    try:
        wait_for(server.ready, 45)
        initial = server.sample("startup")
        measurements, hashes, warm = [], [], []
        with closing(http.client.HTTPConnection("127.0.0.1", server.api, timeout=20)) as connection:
            for wave in range(3):
                for team in range(9):
                    elapsed, digest = read_team(connection, team)
                    phase = "cold" if wave == 0 else "warm"
                    measurements.append([label, mode, phase, wave, team, f"{elapsed:.6f}", digest])
                    hashes.append(digest)
                    if wave:
                        warm.append(elapsed)
            warmed = server.sample("warm")
            if initial[2] != 0 or warmed[2] != 80000:
                raise RuntimeError(f"unexpected cold/warm cache Event counts: {initial[2]}, {warmed[2]}")
            appended = 0
            capacity = [[label, mode, appended, *warmed]]
            for step in range(33):
                count = 2 if step == 0 else 1
                write_events(pg, db, appended + 1, count)
                appended += count
                elapsed, digest = read_team(connection, 0)
                row = server.sample(f"append_{appended}")
                if row[2] != 80000 + appended:
                    raise RuntimeError(f"inexact cached Event count after {appended} appends")
                capacity.append([label, mode, appended, *row])
                measurements.append([label, mode, "append", appended, 0, f"{elapsed:.6f}", digest])
                hashes.append(digest)
        durable = int(pg.sql(db, "SELECT count(*) FROM azami_ledger_events"))
        if durable != 80000 + appended:
            raise RuntimeError("unexpected persisted Event count")
        fingerprint = hashlib.sha256("".join(hashes).encode()).hexdigest()
        first_ms = measurements[0][5]
        p95 = sorted(warm)[math.ceil(0.95 * len(warm)) - 1]
        summary = [label, mode, started, instant(), f"{os.getloadavg()[0]:.3f}", *initial[:2],
                   *warmed[:2], warmed[2], warmed[3], durable, first_ms,
                   f"{statistics.median(warm):.6f}", f"{p95:.6f}", fingerprint]
        output["runs"].writerow(summary)
        output["reads"].writerows(measurements)
        output["append"].writerows(capacity)
        print(f"{label}: {warmed[2]} warm Events, {durable} after append", flush=True)
        return fingerprint
    finally:
        server.stop()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("pg_bin", type=Path)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--legs", default="A1,A2,A3,B1,B2,A4")
    args = parser.parse_args()
    legs = [(label, mode) for label, mode in LEGS if label in args.legs.split(",")]
    artifacts = {"A": args.baseline.resolve(), "B": args.candidate.resolve()}
    args.output.mkdir(parents=True, exist_ok=True)
    schema = {
        "runs": "leg variant start_utc end_utc load1 startup_rss_kib startup_anon_kib warm_rss_kib "
                "warm_anon_kib warm_events warm_unused_b final_events first_ms warm_p50_ms warm_p95_ms responses_sha256",
        "reads": "leg variant phase wave_or_append team elapsed_ms responses_sha256",
        "append": "leg variant appended rss_kib anon_kib events unused_event_slots_b chunks",
        "conditions": "field value",
    }
    with tempfile.TemporaryDirectory(prefix="azami-hist-", dir="/var/tmp") as temporary:
        root = Path(temporary)
        pg = Cluster(args.pg_bin, root)
        try:
            pg.start()
            pg.sql("postgres", "CREATE DATABASE seed")
            seed = Server(artifacts["A"], root / "seed", pg.url("seed"), seed=True)
            try:
                if seed.child.wait(timeout=90):
                    raise RuntimeError("seed process failed")
            finally:
                seed.stop()
            if pg.sql("seed", "SELECT count(*) FROM azami_ledger_events") != "80000":
                raise RuntimeError("incorrect initial Event count")
            expected = None
            for label, mode in legs:
                files = {k: (args.output / f"{k}.tsv").open("a", newline="") for k in schema}
                try:
                    output = {k: csv.writer(f, delimiter="\t", lineterminator="\n") for k, f in files.items()}
                    for key, file in files.items():
                        if file.tell() == 0:
                            output[key].writerow(schema[key].split())
                    if files["conditions"].tell() <= len("field\tvalue\n"):
                        for tag, binary in artifacts.items():
                            if binary.exists():
                                with binary.open("rb") as item:
                                    output["conditions"].writerow([tag + "_binary_sha256", hashlib.file_digest(item, "sha256").hexdigest()])
                        output["conditions"].writerow(["PostgreSQL", pg.sql("seed", "SHOW server_version")])
                        output["conditions"].writerow(["logical_cpus", os.cpu_count()])
                        output["conditions"].writerow(["allocator", subprocess.check_output(["ldd", "--version"], text=True).splitlines()[0]])
                    fingerprint = run_leg(pg, output, root, label, mode, artifacts[mode])
                    if expected is not None and expected != fingerprint:
                        raise RuntimeError("response digest changed between legs")
                    expected = fingerprint
                finally:
                    for file in files.values():
                        file.close()
        finally:
            pg.stop()


if __name__ == "__main__":
    main()
