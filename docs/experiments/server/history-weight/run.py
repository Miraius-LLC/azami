#!/usr/bin/env python3
"""Sample retained allocations of a disposable Linux Server."""
from contextlib import closing
import csv
import hashlib
import http.client
import importlib.util
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

HERE = Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location("capacity", HERE.parent / "exact-history-capacity" / "run.py")
CAPACITY = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(CAPACITY)
FIELDS = (
    "event_id", "run_id", "assignment_id", "event_type", "actor_member_id",
    "actor_role_id", "actor_session_id", "node_id", "command_id", "causation_id",
    "transition", "actor_kind", "actor_operator_id",
)
WEIGHT_SQL = " + ".join(f"coalesce(octet_length({field}),0)" for field in FIELDS)


def allocations(directory):
    path = directory / "allocator.xml"
    path.unlink(missing_ok=True)
    (directory / "allocator.request").touch()
    CAPACITY.wait_for(lambda: True if path.exists() else None, 10)
    root = ET.parse(path).getroot()
    total = {row.attrib["type"]: int(row.attrib["size"]) for row in root.findall("total")}
    arena = int(root.find("system[@type='current']").attrib["size"])
    return arena - total["rest"] - total.get("fast", 0) + total["mmap"]


def mixed(pg, database, legacy):
    pg.sql(database, """
        UPDATE azami_ledger_events
        SET actor_session_id = repeat('x', 360)
        WHERE run_id = 'run:memory-0' AND event_type = 'message_recorded';
    """)
    steps = 9 if legacy else 4
    pg.sql(database, f"""
        WITH shaped AS (
          SELECT sequence, row_number() OVER (ORDER BY sequence) - 1 AS index
          FROM azami_ledger_events
          WHERE run_id = 'run:memory-0' AND event_type = 'message_recorded'
        ), named AS (
          SELECT sequence, index % {steps} AS step,
                 'task:probe-' || (index / {steps}) AS task,
                 'delivery:probe-' || (index / {steps}) AS delivery

          FROM shaped WHERE index < {24_000 // steps * steps}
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
    """)


def sample(pg, binary, root, name, teams, output):
    server = CAPACITY.Server(binary, root / name, pg.url(name))
    try:
        CAPACITY.wait_for(server.ready, 45)
        before = server.sample("startup")
        initial = allocations(server.directory)
        with closing(http.client.HTTPConnection("127.0.0.1", server.api, timeout=35)) as connection:
            for team in teams:
                CAPACITY.read_team(connection, team)
        after = server.sample("warm")
        live = allocations(server.directory)
        where = "" if len(teams) == 9 else "WHERE run_id = 'run:memory-0'"
        count, encoded = map(int, pg.sql(name, f"""
            SELECT count(*), sum({WEIGHT_SQL}) FROM azami_ledger_events {where}
        """).split("|"))
        if count != after[2] or before[2] != 0 or after[3] != 0:
            raise RuntimeError(f"wrong cache state: {before}, {after}, expected {count}")
        output.writerow([name, count, encoded, initial, live, live-initial,
                         *before[:2], *after[:2], f"{os.getloadavg()[0]:.3f}"])
        sys.stdout.flush()
    finally:
        server.stop()


def main():
    pg_tools, binary, probe = map(lambda arg: Path(arg).resolve(), sys.argv[1:])
    output = csv.writer(sys.stdout, delimiter="\t", lineterminator="\n")
    with tempfile.TemporaryDirectory(prefix="azami-history-weight-", dir="/var/tmp") as temp:
        root = Path(temp)
        pg = CAPACITY.Cluster(pg_tools, root)
        try:
            pg.start()
            pg.sql("postgres", "CREATE DATABASE seed")
            seed = CAPACITY.Server(binary, root / "seed", pg.url("seed"), seed=True)
            try:
                if seed.child.wait(timeout=90):
                    raise RuntimeError("could not seed the synthetic Ledger")
            finally:
                seed.stop()
            CAPACITY.NEUTRAL_ENV.update(
                LD_PRELOAD=str(probe), AZAMI_HISTORY_ALLOCATOR_PROBE="1")
            print("# release_binary_sha256=" + hashlib.sha256(binary.read_bytes()).hexdigest())
            print("# postgres=" + pg.sql("seed", "SHOW server_version"))
            print("# allocator=" + subprocess.check_output(["getconf", "GNU_LIBC_VERSION"], text=True).strip())
            output.writerow("case rows encoded_bytes startup_live_bytes warm_live_bytes delta_live_bytes startup_rss_kib startup_anon_kib warm_rss_kib warm_anon_kib load1".split())
            for name in ("short", "wide", "mixed", "legacy"):
                pg.sql("postgres", f"CREATE DATABASE {name} TEMPLATE seed")
                if name == "wide":
                    pg.sql(name, """
                        UPDATE azami_ledger_events SET actor_session_id=repeat('x',600)
                        WHERE event_type='message_recorded' AND run_id='run:memory-0'
                    """)
                if name in ("mixed", "legacy"):
                    mixed(pg, name, legacy=name == "legacy")
                sample(pg, binary, root, name, range(9) if name == "short" else [0], output)
        finally:
            pg.stop()


if __name__ == "__main__":
    main()
