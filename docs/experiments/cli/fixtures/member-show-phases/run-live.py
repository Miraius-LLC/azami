#!/usr/bin/env python3
"""Compare a regular and side-by-side diagnostic member show from the same seat."""

import argparse
import csv
import os
from pathlib import Path
import subprocess
import tempfile
import time

PHASES = {
    "cli_main", "cli_runtime", "cli_invocation", "cli_member_show",
    "cli_deadline", "cli_config_load", "cli_config_resolve",
    "cli_owned_lookup", "cli_verify_window", "cli_worker_socket",
    "cli_credential_client", "cli_prepare_total", "client_prepare",
    "cli_execute_total", "client_execute", "cli_execute_retry_wait",
    "cli_output", "connection_total", "tcp_connect",
    "rpc_prepare_attempt", "rpc_execute_attempt", "tls_configuration",
}


def measure(binary, env, timeout):
    started_at_us = time.time_ns() // 1000
    started = time.monotonic_ns()
    try:
        result = subprocess.run(
            [binary, "--json", "member", "show"],
            env=env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL, timeout=timeout, check=False,
        )
        result_code = result.returncode
    except subprocess.TimeoutExpired:
        result_code = "timeout"
    return started_at_us, (time.monotonic_ns() - started) // 1000, result_code


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("regular", help="path to the regular azami executable")
    parser.add_argument("probe", help="path to the separate instrumented executable")
    parser.add_argument("output", type=Path, help="new TSV file created with mode 0600")
    parser.add_argument("--pairs", type=int, choices=range(1, 61), default=40, metavar="1–60")
    args = parser.parse_args()

    environment = os.environ.copy()
    environment.pop("AZAMI_MEMBER_SHOW_PHASES", None)
    deadline = time.monotonic() + 105
    probe_observed = False
    probe_attempted = False
    incomplete = False
    with tempfile.TemporaryDirectory(prefix="azami-member-show-") as scratch:
        trace = Path(scratch) / "phases"
        fd = os.open(args.output, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        with os.fdopen(fd, "w", encoding="utf-8", newline="") as output:
            writer = csv.writer(output, delimiter="\t", lineterminator="\n")
            writer.writerow(["pair", "variant", "phase", "start_unix_us", "elapsed_us", "exit"])
            for pair in range(1, args.pairs + 1):
                variants = [("regular", args.regular), ("probe", args.probe)]
                if pair % 2 == 0:
                    variants.reverse()
                for variant, binary in variants:
                    timeout = min(4, deadline - time.monotonic())
                    if timeout <= 0:
                        incomplete = True
                        break
                    env = environment
                    if variant == "probe":
                        probe_attempted = True
                        trace.write_text("", encoding="utf-8")
                        env = dict(environment, AZAMI_MEMBER_SHOW_PHASES=str(trace))
                    started, elapsed, exit_code = measure(binary, env, timeout)
                    writer.writerow([pair, variant, "process", started, elapsed, exit_code])
                    if variant == "probe":
                        for line in trace.read_text(encoding="utf-8").splitlines():
                            fields = line.split("\t")
                            if len(fields) != 4:
                                continue
                            _, phase, begin, duration = fields
                            if phase in PHASES and begin.isdecimal() and duration.isdecimal():
                                probe_observed = True
                                writer.writerow([pair, variant, phase, begin, duration, exit_code])
                    output.flush()
                if incomplete:
                    break
    print(args.output)
    if probe_attempted and not probe_observed:
        print("No phases were emitted by the diagnostic executable.")
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
