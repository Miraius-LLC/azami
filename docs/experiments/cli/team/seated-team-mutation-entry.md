+++
date = "2026-12-16"
topic = "cli"
trial_kind = "diagnosis"
title = "Count connections and RPCs for seated Team rename and close"
status = "Adopted"
reason = "Seated Team rename and close each fell from three connections and seven RPCs to one connection and two RPCs."
+++

# Seated Team mutation connection and RPC counts

## Preregistration

Compare the CLI and Server at `a42122c9` with the candidate built from the
same revision. Use the real-process RPC trace in
`apps/azami/tests/shared_entry_compat.rs` on SQLite and a disposable
PostgreSQL 19 database. Run `team rename` and `team close` on an empty
Team with a verified coordinator. Repeat with independent Team IDs.
Use the same fixture, flags, state, and command IDs across the arms.
Exclude setup and history inspection from the trace.

Count recognized unary RPCs and distinct RPC-bearing CLI-to-Server
connections. Run two baseline and two candidate samples per command and
backend, using the two baseline samples as the A/A comparison. Record
RPC routes and verify the exit status, result IDs, and exactly one
committed transition. Validate the preceding CLI against the candidate
Server on SQLite. The adoption target is one connection and two RPCs per
successful candidate invocation with the existing mutation rules intact.
This trial measures traffic counts.

For the integration recheck, build the baseline in a separate target
directory with `cargo build --locked -p azami --bin azami`. Set
`AZAMI_TEST_TEAM_MUTATION_BASELINE` to the absolute path of that executable.
On a disposable PostgreSQL instance, provide separate empty databases in
`AZAMI_TEST_POSTGRES_TEAM_MUTATION_URL` (candidate) and
`AZAMI_TEST_POSTGRES_TEAM_MUTATION_BASELINE_URL` (baseline), and set
`AZAMI_TEST_POSTGRES_DISPOSABLE=1`. Run from the candidate checkout:

```sh
cargo nextest run --locked -p azami --test shared_entry_compat \
  --run-ignored all -E 'test(/team_mutations_use_shared_entry$/)' --no-capture
```

Compare the `TEAM_MUTATION_SAMPLE,` rows with the recorded CSV. To
reproduce the legacy CLI against the candidate before RPC retirement, use
the candidate revision recorded for this trial. After retirement,
`AZAMI_TEST_RETIREMENT_CLI` selects a preceding shared-entry CLI for SQLite.

## Conditions

The fixture entry point is
[`team_mutation_samples`](../../../../apps/azami/tests/shared_entry_compat.rs).
Both arms used Rust 1.100.1 development builds on arm64
macOS 27.3 with 18 logical CPUs. PostgreSQL 19.0 and the TCP proxy ran on
the same machine as the CLI, Server, and Worker. SQLite used disposable
files. Other work was running on the shared host. The one-minute load
average near the initial measurement was 20.02.

| Executable | SHA-256 |
| --- | --- |
| Clean baseline at `a42122c9` | `758db6e43070c6b70f64de7f39b8f636a8fbe7e225bc53f6bb01d4d641be3cc1` |
| Initial candidate before the recheck diagnostic fix | `317ccce67f5672ac102637afda7f3f80bdd6e0de8407efa4d073cce795ce1247` |
| Final candidate at the same revision with this change | `58f1df00d6768c4f3253cc993937f2a9cf30815bf637ffa4422aac3860220959` |

The first attempt stopped before sampling because the test reused
a moved Team name. The fixture was corrected before the complete run.
The first workspace check exposed two cases sharing an old observation
barrier. The barrier was moved to the recheck after Prepare, and that
recheck now retains the selected actor in its failure diagnostic. The
measurement was rerun and produced identical sample rows.
Each arm ran both samples before moving to the next arm to reuse its
database. Each invocation used a new CLI process. The compatibility
arm ran one sample per command with the preceding CLI and the candidate
Server and Worker.

## Results

| Backend | Command | Baseline | Candidate | Difference |
| --- | --- | --- | --- | --- |
| SQLite | Rename | 3 connections, 7 RPCs | 1 connection, 2 RPCs | 2 fewer connections, 5 fewer RPCs |
| SQLite | Close | 3 connections, 7 RPCs | 1 connection, 2 RPCs | 2 fewer connections, 5 fewer RPCs |
| PostgreSQL | Rename | 3 connections, 7 RPCs | 1 connection, 2 RPCs | 2 fewer connections, 5 fewer RPCs |
| PostgreSQL | Close | 3 connections, 7 RPCs | 1 connection, 2 RPCs | 2 fewer connections, 5 fewer RPCs |

All 16 same-version samples and both compatibility samples completed.
The baseline A/A and candidate repeats had zero spread in either count.
The preceding CLI still used three connections and seven RPCs against
the candidate. All samples returned the expected Team and command IDs
and recorded exactly one transition. The candidate also replayed rename
with the same command ID and result. Retry traffic was excluded.

Baseline traces contained three handshakes, seat discovery, Member
credential preparation and exchange, and the mutation. Candidate traces
contained only `PrepareFormationEntry` and `ExecuteFormationEntry` on
one connection. The counts describe the successful RPC sequence.

The [original sample rows](../fixtures/seated-team-mutation-entry/samples.csv)
have SHA-256
`749d835c5ec537ef865732377f3c9ff1a218d0f5d2b44d95e5a1689ac3359234`.
The focused Server and CLI checks passed on both backends.

## Integration recheck

The candidate includes the seated lists and Task completion routes from
`7718a00b`. Its executable had SHA-256
`33cd30c607b9bfb7eaad80add31805663db0becb21acb357ae64d355b56e88cd`.
The first recheck counted each legacy rename twice because the merged
trace fixture listed the RPC twice. After removing the duplicate trace
entry, all 18 sample rows matched the original CSV byte for byte. On both
backends, each operation still used three connections and seven RPCs on
the baseline and one connection and two RPCs on the candidate.
The preceding CLI completed both operations against the candidate SQLite
Server. Real Execute requests with the same proof also confirmed that a
refused Team mutation spends the proof.

## Actor output recheck

After restoring the Member actor in JSON and terminal output, the
candidate executable had SHA-256
`6d95b61a72fe9d6ae3f5d623c5d02972be67041dcfce78f338791f782b0352fa`.
Use the dedicated PostgreSQL databases in the preregistered command.
The preceding and candidate CLI returned identical JSON, including
`actor`. All 18 sample rows still matched the recorded CSV. A separate
fixture checked the Member and Team line in terminal output.

## Decision

Adopt shared entry for the seated operations on immutable Team IDs.
Keep legacy Member authentication callable for these RPCs through the
migration release. Remove that authentication path in the following
release under [ADR 0003](../../../adr/0003-protocol-transport-and-auth.md).
Explicit Operator calls retain the existing RPCs.

## Revisit conditions

Repeat the pair if authorization, prepare and execute routing, or
transport reuse changes. Confirm one connection and two RPCs per
successful seated mutation, with the same results and committed effects.
