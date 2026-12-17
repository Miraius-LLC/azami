+++
date = "2026-12-15"
topic = "server"
trial_kind = "latency"
title = "Replace a development Server under active PostgreSQL work"
status = "On hold"
reason = "Cold replacement preserved acknowledged effects but surfaced command failures and barred rollback to the old reader."
revisit_when = "Repeat the same SCRAM workload with bounded pre-dispatch recovery and a tested compatible fallback. Require zero failed commands, duplicate or missing effects, and manual recovery."
+++

# Development Server replacement under active work

See the [operational replacement plan](operational-replacement-acceptance.md)
for repeated Server-only and Worker-only trials and fallback verification.

## Preregistration

On a single host, run a cold process handoff from `549c63a0` to
`536b0262` at the same loopback HTTP origin. Use a fresh PostgreSQL 19
database per sample in one isolated SCRAM cluster. Leave one enrolled
`536b0262` Worker running with synthetic pane observations and its
persistent local hook Receipt store. Start replacements after the old
process exits normally on SIGTERM. Preserve origin, credentials, Worker
state, and database across the handoff. The fixture has no deployment
proxy, TLS termination, remote Nodes, or live agents.

Collect one same-version A/A sample and one A/B sample, in that order;
the prior samples are controls for an incident check, not estimates of
tails or a basis for claiming broad support. Use two Tokio Server workers
and an isolated client environment. Build pinned binaries first, record
their identities/digests and machine load, and keep build time separate.
No warm replacement sample. Normal setup operations do not count as
probes.

While the Worker is subscribed, use the real CLI to invoke `task create`,
`task write` (Progress with a unique Command ID), `task read`, and
`task wait` (three-second timeout on a Task with an existing Result).
Start each command family approximately every 250 ms, skipping ticks
while the previous invocation is in flight. Use distinct deterministic
write IDs and fixed synthetic bodies. Begin traffic at least one second
before signaling the old Server and continue for two seconds after Worker
recovery. Submit valid synthetic Codex hooks through `hook-receipt`
over the Worker's real Unix receipt socket, including a pre-admitted
hook delayed until Worker interruption. Count user-visible command
failures even if their original effect eventually appears. Stop an
individual probe after eight seconds and stop the full sample after
45 seconds. Retain all partial results and unobserved boundaries.

Use one monotonic clock for phase boundaries, command start and exit,
Receipt intake, and Worker lifecycle. Record the old exit, replacement
readiness, lost and restored Worker subscription, and for each operation
the last success before an observed failure and first success after it.
Keep transport reply uncertainty separate from downtime. Inspect the
PostgreSQL Ledger for exactly one Event per successful create/write
intent and accepted hook, and for any recorded effect of a failed
invocation. Report duplicates and missing effects separately without
automatically retrying failed writes. Keep the missed reply after COMMIT
boundary and a wait on a Result that is still pending as separate,
unobserved cases unless the fixture deliberately reaches them.

After A/B, verify the replacement has written new ordinary Events and
try the old binary on that same Ledger with the Worker still enrolled.
Record whether the old Server becomes ready and can read the Team.
Treat readiness failure as a rollback boundary. An ordinary-write result
does not establish rollback after new-format Event activation. The
screen passes only with zero command failures, zero missing or duplicate
acknowledged effects, automatic Worker recovery within five seconds of
new readiness, and a pinned rollback decision. No native agent Delivery
claim follows from fake panes or synthetic hook input.

## Conditions

Apple M5 Pro, 18 logical CPUs, macOS 27.3, development builds, PostgreSQL
19.0 (Homebrew), two Tokio threads per Server. Load averages at setup were
5.90, 11.04, and 13.13. The host was shared and runs used the heavy-check
queue. A/A and A/B each had a fresh database, synthetic file-backed
credentials and isolated configuration, and a new enrollment. A/A and
A/B both ran the same candidate CLI and the same persistent Worker
implementation from `536b0262`. There was no host clock offset. API and
hook probes did not depend on production credentials or services.

| Build | Source commit | SHA-256 |
| --- | --- | --- |
| Baseline | `549c63a08fa34660c1861057d8b4f198f4dad973` | `d0e78366634e214ab9d1842f861bbe93d66f0b509a9dfbf4a34aa2af8fe43649` |
| Candidate | `536b02625d02a6ea4f41e919d08a110862cd7158` | `c825e7e55b3920c0c368021248abf69d8edfd2da96a2fe1d62df66347621aca7` |

The baseline executable was built from a pinned source archive and
reports an unknown embedded commit. The candidate reports the commit
above and a clean source tree. The measured entry points were CLI
dispatch and ledger-backed server RPCs, the persistent-receipt Worker
loop in `apps/worker/src/connection.rs:212`, and reader registration
in `packages/storage/src/ledger/event_registry.rs:459`.

### Reproduce

Use artifact paths for the two pinned CLI builds. In a temporary
`536b0262` source archive, copy the
[fixture](develop-server-swap-fixture.rs) into
`apps/azami/tests/develop_server_swap.rs` and append
`#[cfg(unix)] mod develop_server_swap;` to `worker_receipts.rs`. Keep the
source archive and test harness off the ordinary test surface. Prepare a
private PostgreSQL 19 cluster with loopback SCRAM, then use a different
empty database for each run. Keep the process environment isolated with
temporary HOME and XDG directories, no inherited Azami endpoint or
credential overrides, and explicit credentials for the disposable DB.

```sh
export AZAMI_TEST_POSTGRES_DISPOSABLE=1
export AZAMI_TEST_POSTGRES_URL='<disposable loopback PostgreSQL URL>'
export AZAMI_SWAP_ROOT='<fresh short absolute fixture directory>'
export AZAMI_SWAP_BASELINE='<absolute path to 549c63a0 executable>'
export AZAMI_SWAP_CLI='<absolute path to 536b0262 executable>'
export AZAMI_SWAP_REPLACEMENT="$AZAMI_SWAP_BASELINE" # A/A
run-heavy-check -- mise exec -- cargo nextest run --locked -p azami \
  --test worker_receipts -E 'test(=develop_server_swap::measure_develop_server_swap)' \
  --no-tests=fail --success-output final
```

For A/B, set `AZAMI_SWAP_REPLACEMENT="$AZAMI_SWAP_CLI"` and recreate the
fixture directory and database. The measure starts a short-lived
application-level Worker with the production persistent Receipt loop.
A mock provider supplies the confirmed pane and synthetic hook prompts.
Probe Creates, Reports and Receipts are matched to Ledger rows by
Command ID or Delivery ID. The fixture invokes the actual hook command
over the Worker's Unix socket.

## Results

Both measured fixtures exited 0, meaning the collector ran to completion.
The command outcome gate failed in both. The timed command rows below
exclude Team setup, two setup Task creates, and the seed Result. The hook
row includes all submitted hooks, including the held one.

| Operation | A/A attempts | A/A failed | A/B attempts | A/B failed | A/A successful-response gap | A/B successful-response gap |
| --- | ---: | --- | ---: | --- | ---: | ---: |
| `task create` | 13 | 1 unavailable | 13 | 1 unavailable | 541.57 ms | 488.55 ms |
| `task write` | 13 | 1 Member credential rejected | 13 | 0 | 541.02 ms | 556.15 ms |
| `task read` | 13 | 1 unavailable | 13 | 1 unavailable | 540.90 ms | 516.84 ms |
| `task wait` | 13 | 1 unavailable | 13 | 1 unavailable | 539.98 ms | 515.83 ms |
| Hook | 14 | 0 | 14 | 0 | — | — |
| **Total** | **66** | **4** | **66** | **3** | | |

Unavailable was `client_unavailable` (exit 8). The A/A write was
`client_member_credential_rejected` (exit 15). The successful-response
gap brackets failures between observable exits, or brackets the signal
if the operation had no failure. It includes the 250 ms sampling cadence
and is not continuous API downtime. Hook traffic is generated by the
delivery stream, so its cadence differs. In A/B, first failure to first
recovery was 248.16 ms for create, 273.04 ms for read, and 272.96 ms for
wait. The longest individual A/B write completed successfully in
330.39 ms. These are individual screening observations, not latency
percentiles or a causal comparison between revisions.

| Monotonic interval | A/A | A/B |
| --- | ---: | ---: |
| SIGTERM to old exit | 6.59 ms | 8.17 ms |
| SIGTERM to new readiness | 61.34 ms | 59.16 ms |
| Worker interruption to restored connection | 142.27 ms | 191.26 ms |
| Readiness to restored Worker connection | 84.84 ms | 136.72 ms |
| SIGTERM to local acknowledgement of the interrupted hook | 17.68 ms | 19.21 ms |

The Worker was left running in both samples. The held hook was accepted
after the old process exited and before replacement readiness, then
recorded exactly once. All 14 successful hooks per cohort had one
matching Receipt. No successful create or report was missing, and no
measured durable effect appeared twice. The failed create and write in
A/A and the failed create in A/B had no matching durable write. They were
not replayed manually. Those omissions are failed requested operations,
separate from the count of missing acknowledged effects, which was zero.
No controlled lost-after-COMMIT response, pending-Result wait, or real
agent turn was measured.

A/B opened the old Ledger, served existing reads and wrote new Tasks and
Reports. After those writes, the baseline process refused readiness with
`Use a server that can read the activated ledger Events.` The read-only
registry comparison found `delivery_deferred` v3 and `run_roles_added` v1
active only in A/B. The Ledger contained no rows written in either of
those formats. Reader registration checks activated pairs and can activate
new pairs at startup under the writer fence. An old image is therefore
not a fallback for this in-place replacement, even when the workload
only uses shared writes. These results do not establish whether a
different compatible rollback binary can read that Ledger.

### Rollback evidence

The [rollback extract](develop-server-swap-rollback.json) preserves the
original `server_failed` diagnostic with `retryable: false` and the
complete active Event registry and stored Event counts for both cohorts.
The extract retains only diagnostic fields and Event data. Its SHA-256
is `1060d2cb7cc5057de4dd4318e875e715c04bf687c4c13b58cd441447943d50fe`.

The registry and row counts came from read-only queries against the same
disposable trial Ledgers after replacement and rollback had ended:

```sql
SELECT event_type, schema_version
FROM azami_ledger_active_events
ORDER BY event_type, schema_version;

SELECT event_type, schema_version, COUNT(*)
FROM azami_ledger_events
GROUP BY event_type, schema_version
ORDER BY event_type, schema_version;
```

| Event type | Version | Active in A/A | Active in A/B | A/B stored rows |
| --- | ---: | --- | --- | ---: |
| `delivery_deferred` | 3 | No | Yes | 0 |
| `run_roles_added` | 1 | No | Yes | 0 |

The original local artifacts had these SHA-256 values:

| Source | SHA-256 |
| --- | --- |
| A/A active registry | `e8a1f5672f6b03bdff030db4617ad810c66b451e8e5f85ea82248ba21d68a369` |
| A/B active registry | `81aa045c27b69e80506d6ad361af0b595a7fce127818b7f27583d54a6571aa2a` |
| A/A stored Event counts | `0ffabdbad071a62f97acd7cd4d29f91dad9868517fa1de4ae44028f422f6846c` |
| A/B stored Event counts | `d6963d573785966645432faaa15a49fc50d42811bd0efdf81f4e57da9a9ff4c4` |
| A/B rollback Server log before extraction | `750d356e485af3afdece760736ba2cd4b9a50cc60d5dd8e5597cfa6dc59860d4` |

The first collection stopped at compile time because the Worker future
required a local executor. The second reached baseline readiness and
stopped at Receipt socket setup because the fixture had created a
non-private directory. The third used the wrong CLI timeout syntax
(`3s` instead of `3`), so the wait rows were invalid. Its observations
and both early readiness traces are retained. The measured pair used
only fixture corrections, with both Server binaries unchanged. The
[original sample records](develop-server-swap-samples.jsonl) contain
every emitted trace row and the cohort label. SHA-256 of the indexed
record is `935ca5d04411092610772ecd26e1b1e4afa40f97659fc1a1f1aca1d1f9af91ef`.
Original measured trace SHA-256 values were
`486e6ebca1bf01d1bacc2046d40c818321e3412e4f3105c01c62961aa50e53b7` (A/A)
and `963195fdd41fae98ca03c64cfab1d9f484b47dd4bcc8bde9256d31e30ddf3a27` (A/B).
Both Server processes and the disposable cluster were stopped after
collection.

## Decision

This pair does not meet the ordinary replacement target of zero failed
commands, zero duplicate or missing work, and zero manual recovery.
Running work and durable evidence survived, but the uncommitted command
attempts would need recovery. Do not treat this cold handoff as an
unattended upgrade of the active deployment. Supply a compatible
roll-forward or rollback artifact and validate it against a copy of the
post-switch Ledger as part of the candidate verification. A verified
pre-switch backup protects recovery of that earlier state. It cannot
preserve later accepted writes if used as a live replacement.

### Design options

| Option | What it covers | Remaining boundary |
| --- | --- | --- |
| Keep a single active Server and make client preparation/deadline handling span a routine handoff | Smallest change. With one bounded monotonic deadline, wait through transient preflight/connection failures and an explicit pre-dispatch drain response. Re-resolve a lost server-issued credential only for the same verified seat and preserve the original command and input. Reads and wait can resume without changing their target or cursor. | A request that may have committed needs authoritative reconciliation by original Command ID. Do not retry a write on a timeout alone, silently change actor, or clear a receipt/admission fence. |
| Stage the candidate before routing requests to it | Pre-pull and validate the fixed build, and test migration and reader admission on a separate disposable copy. Keep a stable origin and route only after the replacement is ready. This reduces the gap without introducing a second active writer. | A load balancer or a short process gap still interrupts old connections and invalidates process-local Member credentials. Readiness alone does not prove healthy Worker observation or Report recovery. |
| Keep two Servers live during a handoff | Could cover more of the listener gap once there is a well-defined active owner. | PostgreSQL advisory locking serializes writes, but Worker generations, observation projection and Member credentials are process-local. A shared-origin load balancer can split freshly authenticated Member calls and Worker traffic across instances. A standby would need a serving and admission fence, explicit Worker ownership handoff and compatible reader/codec activation rules. |

Start with option one plus staged artifacts. Add a typed, definitive
pre-dispatch unavailability response and carry it through member
preparation, create, read and wait using one bounded budget. For an
interrupted write with uncertain delivery, reconcile by Command ID and
the original verified actor and input. Return a recorded result when
found. Send a new attempt only when the prior one is definitively
uncommitted or the command contract proves that the exact replay cannot
produce a second effect. Keep the same ID, body, and verified binding.
Treat ambiguous authorization and binding changes as explicit failures.

A/A credential rejection is consistent with a server-local credential
crossing a process boundary. The sample does not prove where the old
credential was rejected. Instrument the preparation and dispatch stages
before introducing any credential retry. Do not assume all exit 8 or
exit 15 responses are safe to resend. Reuse existing Report retry and
Worker Receipt replay paths where their proof already applies.

Before promising binary rollback, make Event activation an explicit
deployment boundary. A first iteration can require a previously tested
reader-compatible fallback. A subsequent design could defer optional
Event activation during a finite rollback window using an explicit
compatibility floor under the writer fence. The old reader's normal
retirement must not silently clear that floor or revert activated
pairs. Do not advertise a write capability while its Event version is
unavailable. Retain the existing monotonic activation after commitment
and review that change separately from reducing the connection gap.

## Revisit conditions

Repeat the same PostgreSQL workload after the client change with
multiple A/A and A/B pairs. Inject a lost reply immediately after COMMIT
and a truly pending wait. Verify one durable result and one accepted
hook Receipt with the original IDs, no actor switch, and successful
completion without manual action. Verify reader admission for the
declared fallback after the intended activation state. Exercise the same
checks with production-like transport before claiming an unnoticed
deployment for remote callers.
