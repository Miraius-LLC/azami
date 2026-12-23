+++
date = "2026-12-24"
topic = "cli"
trial_kind = "diagnosis"
title = "Attribute live Worker status latency"
status = "Adopted"
reason = "Reuse live Worker observations and build identity. With verified launchd ownership, isolated macOS status had p50 70 ms and p95 77 ms."
+++

# Attribute live Worker status latency

## Preregistration

The installed baseline measured roughly 0.5 s at the median. Determine
which existing step dominates `azami --lang en worker status --json` on
a loaded Mac before proposing a change. Suspects include service-manager
child processes, provider qualification, and the managed Worker request.
Measure from process launch through exit, then attribute the same
invocation using nested monotonic spans. Keep the same installed
registration, running host and delivery child, service configuration and
output mode. Stop if an adapter adjustment is pending or the probe
would require changing the deployment. No candidate behavior change or
adoption decision belongs to this measurement.

Use one first observation and 20 warm observations with a new process
each time. Take two installed observations and one timed release
observation in each paired round. Alternate the position of the timed
call. Compare JSON bytes and exits in memory and publish only timing,
generic states and equivalence flags. The first observation uses the
existing OS cache. Use the arithmetic midpoint median, nearest-rank p95,
and min–max. At n=20 the nearest-rank p99 is the maximum and serves as
a descriptive endpoint. Exclude failed invocations from latency
statistics and report them separately.

## Conditions

- Live Apple Silicon Mac, macOS 27.3 (26C62), model Mac17,16,
  18 logical CPUs (6 performance, 12 efficiency), no affinity or
  explicit resource limit. Physical host, ordinary cache, serial
  observations in the shared check slot. Other workloads remained
  active. One-minute load ranged from 23.63 to 24.62 for the first
  paired run. Per-round load is in the raw files.
- Original comparison uses the installed clean `8fbcc3d63926dc0096db73a913e226ecbea0883f`
  build used for the live CLI baseline at
  `4b9803b6:docs/experiments/cli/command-latency-baseline.md`. The traced release uses
  `ac17edf416578d4ca6be3b562c836cb0fdd96e22`, whose difference from
  the installed revision is a Server Windows test file, plus the
  linked instrumentation. Rust 1.100.1, Bun 1.5.0.
- Input: an installed, loaded and managed local Worker with an
  available Herdr endpoint and Codex executable. Use the existing
  login environment for both builds. Check that the pending adapter
  marker is absent before each call. No files from the service,
  output body, process IDs, pane IDs or credentials are retained.
  The reproduction harness preserves only a Boolean comparison of
  the observed Worker PID within each run.
- The first attempt to run the paired harness passed the wrong Bun
  argument indices. The first installed process ran, then the
  harness failed before launching the traced binary. No paired
  sample was accepted from that attempt. The runs below use the
  corrected argument handling.

## Results

### Whole-command controls

Values are milliseconds. The historical row uses the original report.
The current single-arm run preceded the traced build. Each paired arm
has 21 successful invocations and zero refusals or timeouts.

| Series | First | Warm n | Warm p50 | Warm p95 | Warm min–max | First / second half warm p50 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Earlier installed baseline | 302.067 | 20 | 490.585 | 765.514 | 185.005–812.090 | See baseline evidence |
| Current installed, single arm | 552.059 | 20 | 760.453 | 1,290.053 | 453.135–1,387.652 | 808.153 / 722.426 |
| Paired installed A1 | 271.824 | 20 | 587.533 | 1,176.995 | 209.885–1,308.625 | 458.003 / 814.157 |
| Paired installed A2 | 173.326 | 20 | 361.930 | 1,002.140 | 187.591–1,387.561 | 293.416 / 531.466 |
| Timed release, first paired run | 416.735 | 20 | 412.359 | 1,059.686 | 171.280–1,557.637 | 409.019 / 707.266 |

All 21 paired sets had byte-identical JSON and the same observed Worker
PID. The p95 absolute installed A/A difference was 540.176 ms. The paired
median of the timed release minus the mean of its two installed
observations was +0.568 ms, within that spread. The observed p50 and p95
differences between binaries or time windows cannot establish a speedup
or instrumentation overhead. The attribution below compares spans in
each timed invocation itself.

### First-level attribution

Warm timing in ms. Counts are calls within **20 invocations**; where
there are two calls per invocation, the row reports the sum per
invocation. Some rows are inclusive and the medians are calculated
independently. Use individual rows of the raw TSV to reproduce sums.

| Interval | Calls | p50 | p95 |
| --- | ---: | ---: | ---: |
| Whole process | 20 | 412.359 | 1,059.686 |
| Outside Rust main, including spawn and exit | 20 | 4.415 | 6.104 |
| CLI parse and language/config presentation setup | 20 | 0.811 | 1.012 |
| Tokio runtime creation | 20 | 0.227 | 0.292 |
| Worker status, inclusive of the following leaf intervals | 20 | 406.086 | 1,052.679 |
| launchctl service and enablement, total | 40 | 58.757 | 64.931 |
| ↳ launchctl print | 20 | 30.527 | 33.884 |
| ↳ launchctl print-disabled | 20 | 28.410 | 32.181 |
| ↳ spawn / wait loop / output read, each summed over both | 40 each | 0.663 / 55.953 / 0.208 | 1.955 / 60.036 / 5.189 |
| Herdr availability probe, including local socket and terminal verification | 20 | 284.018 | 929.739 |
| Codex capability check, `codex queue --help` | 20 | 11.303 | 16.439 |
| Managed Worker status over local socket | 20 | 0.124 | 0.363 |
| Selected and running delivery child identity, inclusive | 20 each | 26.111 / 26.189 | 27.804 / 27.956 |
| ↳ Two Azami `--version` children, total | 40 | 51.455 | 53.581 |
| Running host identity, including process metadata | 20 | 0.251 | 0.303 |
| ↳ Saved build identity file | 20 | 0.071 | 0.101 |
| ↳ Fallback stderr tail | 0 | — | — |
| Other work inside status, paired arithmetic residual | 20 | 0.338 | 0.516 |
| Render and write JSON | 20 | 0.024 | 0.043 |
| Azami Server calls | 0, code path | — | — |

On this cohort, roughly 70% of status time at the typical per-call
ratio was in the Herdr probe. The process that took 1,557.637 ms
contained a 1,436.757 ms probe. The regular running build identity
used a small saved file and matched the live process in every
invocation. Rendering constructs log inspection commands. It does
not execute them.

The service branch returns before the Server-client path.
`server_connection` stays `unknown` in status. The managed Worker
query is a read over its local Unix socket with a 500 ms deadline,
and actual replies were well below it in this run. Herdr's socket is
a different local endpoint. No Formation seat or Ledger query is
needed. The provider probe still performs terminal and conversation
checks across a fresh view of the windows.

The two `launchctl` subprocesses and two Azami version subprocesses
use a 20 ms polling sleep in their wait loops. The time inside the
measured wait interval includes actual child execution and
scheduling. This experiment cannot divide it into those components.
On Linux the corresponding service manager uses systemd inspection,
`loginctl` for linger and a definition symlink for enablement. Linux
timings and Windows timings were not measured.

### Inside the Herdr probe

The independent follow-up paired series had one-minute load 19.67–22.36.
All 63 invocations exited successfully. All 21 paired sets had identical
JSON and the same observed Worker PID. The installed A1/A2 medians
were 318.860/295.116 ms and the p95 absolute A/A difference was
282.286 ms. The timed whole-command first observation was 285.585 ms.
Its warm p50/p95 were 280.897/650.879 ms, with range 156.705–854.241 ms.
The paired median difference against the mean of the two controls was
−32.918 ms, within A/A variation.

| Herdr phase | Calls in 20 warm statuses | p50 (ms) | p95 (ms) |
| --- | ---: | ---: | ---: |
| Provider probe, inclusive | 20 | 159.100 | 526.253 |
| Lifecycle subscription | 20 | 0.267 | 110.317 |
| Stable snapshot | 20 | 1.110 | 1.972 |
| Initial Claude conversation reconciliation | 20 | 2.910 | 112.237 |
| Window rebind / session verification pass | 20 passes, 17 panes per pass | 79.094 | 412.443 |

The slowest detailed observation spent 726.497 ms in the provider,
including 510.832 ms in window verification, 110.283 ms on subscription
and 104.037 ms on Claude reconciliation. The window pass visits each
pane serially. The read to establish the stable snapshot was 1.280 ms
in this same call. These spans measure complete phases and do not split
socket scheduling from remote execution. The pane count is an inventory
size, not a count of successful conversation matches.

### Code and prior measurements

- `apps/azami/src/worker_service.rs:1729–1888` is the status path.
  `Launchctl::output` at lines 161–205 and `executable_build` at
  lines 1973–2006 contain the child waits. `running_build` at line
  2025 looks up the host identity and falls back to the bounded stderr
  tail if needed. `apps/azami/src/managed_worker.rs:729–748`
  supplies the local Worker request.
- `plugins/herdr/src/service.rs:61–77` returns a Boolean from
  `observe().await?.initial`. The status call passes no expected
  window. `plugins/herdr/src/observation.rs:142–183` establishes
  the subscription and performs both reconciliation phases anyway.
  The serial pass is at lines 220–234. This is the work obscured
  by the single availability flag.

#### Earlier startup and service measurements

| Record | Measured boundary | Earlier result (ms) |
| --- | --- | --- |
| [All-commands census](../startup/all-commands-census.md#command-coverage) | CLI launch through exit. The ranked census excluded Worker install, status, restart and uninstall as local service management. | `--version` 8.5 p50 / 19.4 max in the base series. Cohort medians 8.2–10.8. Worker status unmeasured. |
| [CLI presentation startup](../startup/cli-presentation-startup.md#results) | Linux debug `azami --lang ja --version`, fresh configuration, whole process, 40 samples per A/B arm. | p50 / p95 12.153 / 15.120 → 11.836 / 15.537. The A/A baseline was 14.354 / 35.519. Release startup was outside the trial. |
| [Early help and version dispatch](../startup/cli-runtime-startup.md#stage-1-results) | Linux release, whole process, 30 A/B pairs per command. | English help p50 / p95 6.284 / 10.664 → 5.129 / 10.218. English version 6.603 / 12.627 → 3.842 / 6.357. |
| [One Tokio worker for short-lived commands](../startup/cli-runtime-startup.md#stage-2-results) | Linux release, whole process. `status --run` used a deliberately unavailable loopback endpoint. Worker commands retained the original runtime setting. | `config explain` p50 / p95 7.557 / 24.638 → 4.412 / 20.133. `status --run` 38.660 / 66.210 → 33.536 / 49.221. |
| [Managed restart rehearsal](../../worker/stage-one-managed-rehearsal.md#results) | Disposable macOS LaunchAgent. The rehearsal invoked install, status and restart and checked the reported PID, build and observations. | Individual service calls and Worker status elapsed time unmeasured. The timed 910 ms observation was a hook during an injected outage. |
| [Installed Worker restart follow-up](../../worker/single-worker-stage1.md#installed-worker-restart-follow-up) | Hook invocation through durable local intake during actual service restarts, 20 per OS. The harness requested startup 50 ms after launching the hook. | Linux p50 / p95 111.00 / 163.60. macOS 512.55 / 556.20. These include the fixture gap and service scheduling. |
| [End-to-end wait survey](../../worker/end-to-end-wait-survey.md#results) | Managed Worker replacement through active, five local fixture runs. The phase includes image pinning, child launch and readiness. | 414.6 p50 / 429.2 max. There is no service inspection subprocess timing in the phase. |
| [This trial](#first-level-attribution) | Loaded macOS Worker status, 20 warmed calls with one launchctl invocation per operation. | `print` 30.527 / 33.884 p50 / p95. `print-disabled` 28.410 / 32.181. Their per-sample sum was 58.757 / 64.931. |

The Worker records and their raw journals measure surrounding startup,
restart, or Receipt milestones. They do not give elapsed samples for
individual `launchctl`, `systemctl`, or `loginctl` queries. The
figures for the two launchctl queries above come from this trial.
Current parse and runtime together account for about 1 ms at the
median. The much larger current variation is in the Herdr probe.

The installed command baseline at `4b9803b6` used the same command
and installed CLI revision. Large absolute differences within the
two current A/A series prevent attributing the differences between
time windows to a code change.

### Round trips and Worker-held state

Use the [December 16 census columns](../startup/all-commands-census.md#command-coverage)
for Server connections, Server requests and SQL. Local IPC and processes are
counted separately. These counts cover one successful loaded macOS status
invocation with the registration settled.

| Command and cohort | Server connections | Server RPCs | SQL round trips | Local Worker calls | Herdr calls | External processes |
| --- | ---: | ---: | ---: | ---: | --- | --- |
| `worker status`, December 16 census | Not measured | Not measured | Not measured | Not measured | Not measured | Not measured |
| `--version`, December 16 control | 0 | 0 | 0 | Outside census | Outside census | Outside census |
| `worker status`, this trace | 0 | 0 | 0 | 1 status request | 1 full observation, containing 1 lifecycle subscription, at least 1 snapshot request and per-pane verification. Exact nested RPC count unmeasured. | 5: 2 launchctl, 2 Azami version, 1 Codex help |

The zero Server and SQL counts follow from the status dispatch returning
through local service handling before constructing a Server client. SQLite
and PostgreSQL are outside the measured command path. Future measurements
that reach the Server use an isolated PostgreSQL 19 deployment as the
primary cohort and SQLite as a reference. Include the same local
counts and count actual nested provider requests, including repeated snapshot
reads and per-pane probes, alongside elapsed time.

Check the managed Worker reply first. It already carries the adapter
endpoint, active delivery PID and readiness. An endpoint match establishes
the configuration that the Worker uses, while availability requires a live
observation from the current Worker generation. Evaluate supplying that
existing observation state in the same local status round trip. The target
for a loaded, matching Worker is to eliminate the CLI-initiated Herdr
observation. Compare missing evidence, disconnection and a responding
provider with zero panes before deciding when a separate small probe is
needed. The same reuse question applies to repeated local checks in the
held Task wait baseline at
`4b9803b6:docs/experiments/cli/command-latency-baseline.md`. This status
trial did not measure or change that command.

The [Worker admission trial](../../server/worker-observation-admission.md#results)
removed the seated-window read for initial or unchanged Snapshots on
PostgreSQL 19, reducing the paired admission-wait p95 by 9.23–9.53 ms.
The possible-loss path still reads the seat and rechecks it at the writer.
That gives a precedent for reusing observed state at the point where it is
already known. [Member binding verification](../../worker/member-local-binding.md)
also distinguishes unavailable evidence from a known mismatch. Its fixture
establishes correctness, with no latency result for the local check.

### Follow-up: availability, build identity, and service manager reads

Reused the same installed Worker and detailed release probe. In each
round, ran the traced status, the two direct manager reads, and a single
Herdr snapshot query, in that order. The first observation and 20 warm
ones all completed. Load was 13.87–16.34 and the observed host PID stayed
the same. The direct probes have different boundaries from the calls
wrapped by status. Order and load were not balanced for a
replacement-policy A/B comparison. [Procedure and raw samples](../fixtures/worker-status-latency/followup.md).

| Interval | Calls in 20 warm rounds | p50 (ms) | p95 (ms) |
| --- | ---: | ---: | ---: |
| Traced status, end to end | 20 | 458.602 | 802.967 |
| Herdr availability during status | 20 | 322.043 | 666.304 |
| ↳ Lifecycle subscription | 20 | 106.279 | 111.122 |
| ↳ Stable snapshot | 20 | 1.441 | 115.472 |
| ↳ Initial Claude reconciliation | 20 | 3.542 | 214.545 |
| ↳ Window/session verification | 20 | 147.768 | 517.873 |
| Direct Herdr `session.snapshot` control | 20 | 108.134 | 112.650 |
| Managed Worker local reply in status | 20 | 0.154 | 1.559 |
| Azami version children, summed in each status | 40 | 49.472 | 55.038 |
| launchctl reads wrapped by status, summed | 40 | 57.644 | 61.574 |
| Direct `launchctl print` | 20 | 4.418 | 5.934 |
| Direct `launchctl print-disabled` | 20 | 4.799 | 5.835 |
| Direct launchctl reads, summed | 40 | 9.423 | 11.193 |

All direct snapshots agreed with the full probe's available state in
the 21 healthy rounds. The one-shot control still adds a local
request. It does not verify that an existing subscription is usable.

**Herdr state from the Worker.** In all 21 replies, the active
Worker's adapter endpoint matched the installed plan. The reply
contains the endpoint alone, with no observation timestamp or outcome.
The mixed observer already receives subscription, loss of continuity,
failed reconnection and renewed snapshot signals. Native observation
can remain healthy while Herdr is down. Use the health of the Herdr
source in the current delivery generation, bound to the endpoint.
Count a successful empty snapshot as available and clear the live state
on continuity loss. Report last attempt/outcome and last success
separately. An idle stream can emit no pane changes. Successful refresh
in the provider's existing five-second quiet reconciliation provides
a timestamp even when the layout has not changed. The steady path can
reuse these facts in one Worker status reply. One direct read is a
fallback to evaluate for missing Worker evidence. This would report
latest observed health with a possible observation lag. The healthy
samples do not validate equivalence to an immediate fresh probe under
failure.

**Versions.** The host build is already read from the startup identity
file. The status reply carries a delivery PID and executable
fingerprint, with no reported build version. The actual child can
supply its build through the existing ready/attachment path to remove
the running child's `--version` process. The selected executable
describes what will run on the next start. It matched the delivery
build in these 21 live samples, but replacing the executable on disk
can change it while the Worker is still running. To remove both
probes while preserving both meanings, the selected build needs
verified metadata from installation/selection, or an explicit decision
about which build the display needs. Publishing only the running
Worker's version covers one probe.

**Service manager.** Direct `print` returned the same running PID as
status in all 21 rounds and supplied the loaded job state. It had no
explicit top-level disabled field in this live shape.
`print-disabled` supplied the separate enablement override decision,
which matched the current CLI on all 21 rounds. A running process
does not establish what the manager will start at the next login.
One query is sufficient for the loaded job and PID. If the live
Worker can answer its own running state from an identified local
endpoint, one separate query can supply current enablement. Today
managed status takes its host PID from the manager job before
querying the socket. Trying the socket first requires binding the
reply to the current registered host through the existing local
identity checks. A stopped or missing Worker cannot supply that
evidence. Keep that case in the manager fallback comparison. The
9.423 ms direct median makes the current 20 ms polling wait a
candidate for separate evaluation if both manager facts are kept.
The direct control does not measure a changed wait or its benefit.

| Path | Server connections / RPC / SQL | Worker IPC | CLI Herdr | Manager reads | Version subprocesses |
| --- | --- | ---: | --- | --- | --- |
| Measured healthy status | 0 / 0 / 0 | 1 | 1 full observation | 2 | 2 |
| Candidate, matching Worker provides fresh state and child build | 0 / 0 / 0 | 1 | 0 | 1 if current manager enablement is displayed separately | 1 for selected build unless trusted selection metadata exists |
| Worker unavailable | 0 / 0 / 0 | Unavailable | At most one direct availability read to evaluate | Existing manager fallback | Only build data applicable to the state |

The candidate rows are a count budget. PostgreSQL 19 remains the
primary backend for Server experiments. These controls are local.

Three existing local fixtures passed: a real disposable LaunchAgent
showed the selected build change before the running build; a recreated
Herdr socket discarded its invalidated snapshot before recovering;
and the mixed Worker kept a native pane across adapter start and
stop. The fixture command is in the [reproduction notes](../fixtures/worker-status-latency/followup.md#isolated-correctness-fixtures).
These are checks of the existing guarantees, not of a status field
that the Worker has yet to publish.

## Decision

**Initial decision, on hold.** Prioritize the status-only availability question. Its
read path asks whether the provider responds and displays a Boolean,
while the existing probe establishes an observation used for much
stronger window guarantees. Evaluate an existing small Herdr read for
status only if current Worker-held observation cannot answer it. A one-shot
`session.snapshot` is a candidate for that case.
Compare how either option reports a missing socket, a disconnected
adapter, a responsive adapter, and a responsive adapter with no
windows. Installation and delivery continue to use their qualified
observation contracts. Removing the two launch-service waits or
combining the two version children are secondary directions of about
59 ms and 51 ms respectively in the first run. Those figures bound
the measured spans, not achievable savings.

Subtracting the observed provider span leaves a p50 of about 123 ms
and p95 of about 129 ms inside status in the first series. This is an
arithmetic decomposition of measured calls. There was no candidate
implementation or measurement of reduced status latency.

## Initial revisit conditions

Choose the availability semantics and candidate with the maintainer.
Repeat at least 20 serial A/A and A/B pairs on the same loaded
managed service and pinned builds. Require equivalent output and exits
for applicable live, absent and disconnected cases, then check whether
the warm p95 falls below 500 ms and the paired median improves beyond
the comparable A/A variation. Recheck macOS first. Assess Linux under
its own workload and service manager before making platform-wide
claims.

## Originals and reproduction

The tracked [evidence directory](../fixtures/worker-status-latency) has
the aggregate-safe raw TSVs, SHA-256 [manifest](../fixtures/worker-status-latency/SHA256SUMS),
the detailed build digests in installed/traced order, and the exact
[measurement patch](../fixtures/worker-status-latency/status-timing.patch).
The first traced binary was replaced by the detail build before its
binary digest was captured. Its exact source can be reconstructed from
the two Azami hunks of the same patch. Raw stdout, diagnostic payloads
and paths from the live configuration were consumed only in memory.

Run from a disposable worktree at the recorded revision. Save the
patch path from the experiment checkout before switching to that
revision. For the first-level run, add these `git apply` arguments:
`--include=apps/azami/src/main.rs --include=apps/azami/src/worker_service.rs`.
Use the full patch for the nested Herdr run. Run the initial installed-only
series with the same outer timer and the installed arm alone.

```sh
git apply --unidiff-zero "$PATCH"
run-heavy-check -- cargo build --locked --release -p azami
out=$(mktemp -d /var/tmp/azami-worker-status.XXXXXX)
run-heavy-check -- bun -e '
const [dir,candidate]=process.argv.slice(-2);
const os=await import("node:os");
const marker=Bun.file(process.env.HOME+"/Library/Application Support/azami/org.azami.worker/adapter-update.json");
const cli=Bun.which("azami");
const args=["--lang","en","worker","status","--json"];
const wall=["index\torder\tarm\texit\tms"];
const phase=["index\tphase\tns"];
const count=["index\tcounter\tcount"];
const match=["index\tcontrol_equal\ttrace_equal\tworker_unchanged\tinstalled\tloaded\tmanaged\tprovider\tcodex"];
const load=["index\tload1"];
let firstPid;
for(let i=0;i<=20;i++) {
  const values={};
  let order=0;
  load.push([i,os.loadavg()[0].toFixed(2)].join("\t"));
  for(const arm of i%2?["trace","a1","a2"]:["a1","a2","trace"]) {
    if(await marker.exists()) throw new Error("adapter transition in progress");
    const env={...process.env};
    delete env.AZAMI_STATUS_TIMINGS;
    if(arm==="trace") env.AZAMI_STATUS_TIMINGS="1";
    const t=performance.now();
    const p=Bun.spawnSync([arm==="trace"?candidate:cli,...args],{env,stdin:"ignore",stdout:"pipe",stderr:"pipe"});
    wall.push([i,order++,arm,p.exitCode,(performance.now()-t).toFixed(3)].join("\t"));
    if(arm==="trace") {
      for(const m of p.stderr.toString().matchAll(/^azami-status-phase ([a-z_]+) (\d+)$/gm)){
        phase.push([i,m[1],m[2]].join("\t"));
      }
      for(const m of p.stderr.toString().matchAll(/^azami-status-count ([a-z_]+) (\d+)$/gm)) {
        count.push([i,m[1],m[2]].join("\t"));
      }
    }
    values[arm]=p;
  }
  if(Object.values(values).every(p=>p.exitCode===0)){
    const parsed=JSON.parse(values.trace.stdout);
    const r=parsed.result??parsed;
    if(i===0)firstPid=r.pid;
    match.push([i,values.a1.stdout.equals(values.a2.stdout),values.a1.stdout.equals(values.trace.stdout),
      typeof r.pid==="number"&&r.pid===firstPid,r.installed,r.loaded,!!r.managed,r.provider_availability,r.codex_delivery].join("\t"));
  }
}
await Promise.all([
 Bun.write(dir+"/wall.tsv",wall.join("\n")+"\n"),
 Bun.write(dir+"/phase.tsv",phase.join("\n")+"\n"),
 Bun.write(dir+"/count.tsv",count.join("\n")+"\n"),
 Bun.write(dir+"/output-check.tsv",match.join("\n")+"\n"),
 Bun.write(dir+"/load.tsv",load.join("\n")+"\n"),
]);
' "$out" "$PWD/target/release/azami"
```

For each cohort, use index 0 for the first observation and indices
1–20 for warm statistics. Sum repeated phase tags within each index
before calculating percentiles. The per-arm absolute difference is
the p95 of `abs(a1 - a2)` across warm pairs. The trace comparison
subtracts `(a1 + a2) / 2` at the same index. Compute the status residual
by subtracting the inclusive phase rows once per index. Count phase
observations in the raw TSV and check each result pair against
`output-check.tsv` before comparing.

## Status-only implementation comparison

Compare the baseline and candidate release binaries on the same installed
managed Worker with no adapter transition pending. Keep the endpoint,
running Worker, command arguments and output mode fixed. Run A1 and A2
from the same baseline binary and B from the candidate. Alternate
A1/A2/B with B/A2/A1, recording one first observation and 20 warm rounds.
Report the paired median of B minus the mean of A1 and A2, the p95
absolute difference between A1 and A2, and the warm p50 and p95. The
live registration has an endpoint but no enabled adapter approval.
Compare non-adapter status fields and exits byte for byte and verify
that B omits the endpoint and availability. Exercise the enabled case
with an isolated endpoint fixture, including an empty response and an
unreachable socket.
Keep the candidate only if it removes the window verification work,
preserves the service status evidence, and falls below the earlier
500 ms p95 target in the paired run.

### Implementation results

On the same Mac and toolchain, the one-minute load was 26.74–27.94.
A1 and A2 used one release build of `ac17edf416578d4ca6be3b562c836cb0fdd96e22`
and B used this change. All 63 invocations exited 0. The same ready
managed Worker answered throughout. All 21 rounds had equivalent
non-adapter JSON, and only the baseline displayed an adapter endpoint
or availability. The baseline saw a responsive socket even though
the adapter approval was disabled. No approval or service was changed
for the trial.

| Release arm | First (ms) | Warm n | p50 (ms) | p95 (ms) | Warm min–max (ms) |
| --- | ---: | ---: | ---: | ---: | ---: |
| A1 | 841.608 | 20 | 564.027 | 1,025.962 | 204.393–1,048.629 |
| A2 | 438.225 | 20 | 624.858 | 1,183.596 | 218.906–1,597.714 |
| B | 165.495 | 20 | 127.108 | 149.714 | 112.047–157.034 |

Every warm candidate was faster than both controls in its round.
The paired median was −440.909 ms. The absolute A/A difference
had a median of 318.995 ms and p95 of 701.836 ms. The candidate's
warm maximum was below both control minima despite the baseline
variation. The enabled endpoint used an isolated correctness fixture,
so the p95 result applies to the live disabled configuration.

The first workspace check caught four service-plan assertions affected
by the initial candidate. It had redacted endpoint details from service
action results as well as status. The final candidate limits redaction
to the status command. The intermediate check also caught two test
callers that still passed the previous view selector.

The final release binaries were compared again with the same procedure.
Load was 37.62–44.26. All 63 invocations exited 0, and all 21 rounds
preserved the same ready Worker and equivalent non-adapter JSON.

| Final release arm | First (ms) | Warm n | p50 (ms) | p95 (ms) | Warm min–max (ms) |
| --- | ---: | ---: | ---: | ---: | ---: |
| A1 | 565.255 | 20 | 518.751 | 953.931 | 202.977–1,192.168 |
| A2 | 521.796 | 20 | 440.654 | 752.019 | 230.072–1,021.606 |
| B | 146.472 | 20 | 136.327 | 161.389 | 111.713–218.272 |

The final candidate was faster than both controls in all 20 warm pairs.
The paired median was −379.189 ms. The absolute A/A difference had a
median of 218.481 ms and a p95 of 512.305 ms. [Final raw samples and
digests](../fixtures/worker-status-latency/implementation/final) retain
the run separately from the first candidate.

| Status path | Server connections / RPC / SQL | Worker IPC | Adapter requests from the CLI | macOS manager subprocesses | Azami version subprocesses |
| --- | --- | ---: | --- | ---: | ---: |
| Baseline, saved endpoint | 0 / 0 / 0 | 1 | Subscription, snapshot and per-window verification | 2 | 2 |
| Candidate, disabled or unapproved | 0 / 0 / 0 | 1 | 0 | 2 | 2 |
| Candidate, enabled with a saved endpoint | 0 / 0 / 0 | 1 when running | 1 availability snapshot, no subscription or window verification | 2 | Up to 2 |

The isolated fixture checked that a configured socket receives zero
requests with missing or disabled approval, one snapshot request
when enabled, and that an empty reply succeeds while a disconnected
socket is shown as unavailable. It checked CLI text and JSON for a
stale endpoint. Installation still uses its qualified probe.

**Decision.** Use the small plugin-side read for availability. The
current Worker IPC exposes the endpoint alone. It cannot distinguish
a responsive provider from an outage, and the observed 0.154 ms IPC
round trip contains no health data. Reusing Worker observations for
availability would require carrying endpoint-specific health across
the Worker and supervisor and defining how old evidence is displayed.
A fresh one-shot read uses the measured 108.134 ms median control
with no new status protocol or observation source. Keep the existing
Worker IPC for the fields it already provides.

The running child's own version could replace one subprocess if the
child published its build in the existing local reply. The selected
on-disk build can differ before the next restart, so the same reply
cannot replace both version children. Likewise, `launchctl print`
and `print-disabled` give independent facts about the running service
and its enablement. Keep those calls and their evidence in this change.
The paired candidate meets the p95 target without changing those paths.

[Raw samples and build digests](../fixtures/worker-status-latency/implementation)
record the invocation order, wall time, output equivalence, and service
continuity without storing PIDs, configuration or endpoint values.
Regenerate the summary with the same warm-round median and nearest-rank
p95 described above. To reproduce the run, build A and B with
`cargo build --locked --release -p azami` on the same Mac, use the
same loaded registration with the adapter disabled, and time process
launch through exit in the [paired reproduction](../fixtures/worker-status-latency/implementation/reproduce.md).

## Reuse observations and build identity from the managed Worker

Compare two release builds on the same disposable LaunchAgent with a
ready Worker and an enabled fixture adapter. Run the real
`worker status --json` entry from a fresh process with A1/A2/B and
B/A2/A1 alternating, one first observation and 20 warm rounds. Compare
the stable JSON, live PID, and availability. B adds the timestamp and
uses the existing local response for both observation and build. Verify
that the one-query launchd route matches the fixture's current PID.
Measure the whole invocation and record the individual local calls.
The targets are a median below 50 ms and p95 below 100 ms on that fixture.

### Worker-backed status results

The macOS trial used the same release command and order as the
[previous comparison](#status-only-implementation-comparison), with a
disposable LaunchAgent label, loopback Server and SQLite Ledger. Both
arms inspected the same ready candidate Worker and enabled fixture
adapter. The fixture served valid empty snapshots. No windows, model
invocations, or operations against the daily deployment were needed.
All 63 CLI invocations exited 0. The same Worker and stable JSON
matched throughout. The candidate added the observation timestamp.

| Release arm | First (ms) | Warm n | p50 (ms) | p95 (ms) | Warm min–max (ms) |
| --- | ---: | ---: | ---: | ---: | ---: |
| A1 | 146.506 | 20 | 125.167 | 130.027 | 111.210–130.453 |
| A2 | 126.657 | 20 | 121.905 | 130.520 | 117.422–134.670 |
| B | 22.431 | 20 | 20.402 | 21.790 | 19.503–24.073 |

The median paired difference was −102.586 ms. The median and p95
absolute A/A differences were 4.871 and 16.918 ms. This measures
the ready and enabled path in the isolated fixture. Earlier
measurements on the daily Worker had larger load variation.

| Local operation | p50 (ms) | p95 (ms) | Calls A → B |
| --- | ---: | ---: | ---: |
| launchd job read | 28.333 | 30.725 | 1 → 0 |
| launchd enablement read | 29.235 | 30.797 | 1 → 0 |
| Combined launchd status | 4.576 | 5.604 | 0 → 1 |
| Managed Worker status | 0.182 | 0.207 | 1 → 1 |
| Selected executable version | 28.998 | 30.539 | 1 → 0 |
| Running child version | 30.643 | 30.882 | 1 → 0 |
| Codex capability | 11.944 | 12.797 | 1 → 1 |
| Adapter availability snapshot | 0.152 | 0.215 | 1 → 0 |
| Server connections, RPCs, database round trips | — | — | 0 / 0 / 0 |

The local operations were timed separately in the same fixture after
the paired command run. The snapshot median describes the local
empty fixture, while the earlier 108.134 ms control used a loaded
Herdr session.

**Decision.** Adopt Worker-backed status. The plugin reports its
latest observation and timestamp on successful snapshots, failed
subscriptions, and disconnections. A running Worker with no matching
observation shows unknown. A stopped Worker can use the short adapter
read. Status reads launchd's domain once on the verified running path
and checks that its PID executes the saved command. The existing
detailed inspection remains the fallback when the running path
cannot be verified. The reply uses the child's reported version for
the selected build only while the installed file identity matches.
A replaced or stopped selection can still require a selected-image
version read. Status JSON includes the observation result and time.
The internal file stamp stays in the local Worker reply.

The first isolated trial stopped before sampling because its SQLite
URL was missing the URL separator. The next attempt exposed that
launchd uses a dash for a running job without an exit status. After
correcting the aggregate parser, the fixture verified that the
single launchd query and the selected-image reuse paths were active.
A later argument grouping satisfied Clippy without changing the
calls or behavior measured by the two release binaries.

The [paired reproduction and raw samples](../fixtures/worker-status-latency/worker-observation)
include the digest of each release binary. The local child greeting
includes build identity, so deploy the managed host and child from
the same build.

### Ownership follow-up

The candidate measured at 20.402 ms p50 and 21.790 ms p95 used one
launchd domain query. That summary gives the running PID and enablement
but omits the loaded plist path and the original environment arguments.
The implementation restores detailed inspection of the loaded job and a
separate enablement query. The 22 ms p95 describes the measured candidate
with the shortcut.

Worker-backed adapter state and build identity are still used. The
running path needs no direct adapter request, version subprocess, Server
RPC, or database query. Text output shows when the adapter was last
observed. The managed host checks the child protocol before asking the
current child to retire. A changed greeting requires a new protocol
version, while builds implementing the same version can replace each
other.

The [ownership repeat](../fixtures/worker-status-latency/worker-observation/reproduce.md#ownership-repeat)
used the same isolated Mac LaunchAgent and alternating A1/A2/B order.
A1 and A2 used the earlier shortcut release. B used the reviewed
implementation at `dca690f04`. All 63 invocations exited successfully,
kept the same Worker PID and matched in JSON after command spelling
normalization and removal of the observation timestamp.

| Arm | First (ms) | Warm n | p50 (ms) | p95 (ms) | Min–max (ms) |
| --- | ---: | ---: | ---: | ---: | ---: |
| A1, earlier shortcut | 39.779 | 20 | 18.653 | 20.351 | 17.543–28.236 |
| A2, earlier shortcut | 20.413 | 20 | 18.878 | 19.554 | 17.891–29.173 |
| B, verified ownership | 61.354 | 20 | 69.507 | 76.541 | 57.051–76.832 |

The p95 absolute A/A difference was 0.937 ms. In separate phase samples
the loaded-job query took 28.843 ms p50 and enablement took 30.470 ms
p50. Worker IPC took 0.188 ms p50. The extra launchd query keeps the
tested p95 below 100 ms and moves the median above the 50 ms goal.
