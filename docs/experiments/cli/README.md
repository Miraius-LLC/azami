# CLI experiments

[Experiment guide](../README.md) · [Improvements index](../improvements/README.md)

Write new CLI experiments in the directory for the command being measured.

| Command | Records |
| --- | --- |
| [Team](team/README.md) | Team lists and lifecycle writes |
| [Member](member/README.md) | Member discovery, status, and seating |
| [Task](task/README.md) | Task reads, writes, and waits |
| [Message](message/README.md) | Message reads, writes, and announcements |
| [Pane](pane/README.md) | Pane lists and Picker opening |
| [Agent](agent/README.md) | Agent launch and first output |
| [Node](node/README.md) | Node lookup |
| [Worker](worker/README.md) | Worker enrollment, startup, and status |
| [Server](server/README.md) | Server readiness and startup commands |
| [Startup](startup/README.md) | Help, version, and shared measurements |

The command pages use the [installed CLI baseline](startup/command-latency-baseline.md)
for warm p50 and p95. 🔴 marks p50 or p95 of at least 500 ms. 🟡 marks p95 of
at least 100 ms below the red threshold. Counts cover outgoing Server
connections and RPCs in separate diagnostic traces. Local adapter traffic
is outside that count. A dash marks an unmeasured count.

<!-- Generated topic decisions -->

## Adopted

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-27 | Latency | Project waiting Message counts into Formation Prepare | Adopted | The two-Message follow-up met the paired latency limit for all three commands and kept the existing RPC exchange. | [Record](../cli/member/waiting-inbox-hint.md#results) |
| 2026-12-27 | Latency | Attribute the time in one member show invocation | Adopted | Normal invocations skip localized help construction and retain the same help and failure output. | [Record](../cli/member-show-phases.md) |
| 2026-12-27 | Latency | Keep Picker Settings reads out of the first list | Adopted | Deferred Settings details stayed within the registered first-list timing tolerance. | [Record](../cli/pane/picker-settings-opening.md) |
| 2026-12-27 | Latency | Remove the writer wait from Task lists | Adopted | With the writer held for 250 ms, p95 fell from 267.5 to 20.3 ms for Task list and from 269.1 to 20.3 ms for Task list --all. Both no-lock differences stayed within A/A. | [Record](../cli/read-tail-attribution.md#paired-task-list-writer-lock-comparison) |
| 2026-12-24 | Latency | Reuse the Formation connection for seated Member changes | Adopted | Seated changes used one connection and two RPCs, and median PostgreSQL exchanges fell from 108 to 47 for add and from 86 to 34 for move and delete. | [Record](../cli/member/seated-seating-entry.md#results) |
| 2026-12-24 | Latency | Read sent Message placement Events with the current seats | Adopted | Sent-list preparation eliminated one placement SELECT per invocation while preserving results. | [Record](../cli/read-path-snapshots.md#results) |
| 2026-12-24 | Latency | Wake Team close when a notice receipt commits | Adopted | Receipt wakeup reduced prompt-handoff median from 172.042 to 121.632 ms and unconfirmed closure from 152 to 60 median SQL exchanges while retaining the wait. | [Record](../cli/team/team-close-receipt-signal.md) |
| 2026-12-24 | Latency | Reuse the Codex queue capability in a running Worker | Adopted | Warm delivery started one instead of two Codex children with matched inputs and counted RPCs. Wall time stayed within A/A variation. | [Record](../cli/worker/codex-queue-capability.md) |
| 2026-12-24 | Latency | Worker service inspection and process exit latency | Adopted | After exit notification, Worker restart reaches 92 ms at p95, Worker stop reaches 43 ms, and Node delete reaches 46 ms. Both Node add forms stay below 100 ms. | [Record](../cli/worker/service-command-latency.md) |
| 2026-12-24 | Diagnosis | Attribute live Worker status latency | Adopted | Reuse live Worker observations and build identity. With verified launchd ownership, isolated macOS status had p50 70 ms and p95 77 ms. | [Record](../cli/worker/worker-status-latency.md) |
| 2026-12-24 | Latency | Resolve the adapter target through the Worker | Adopted | The Worker lookup corrected target selection, with no measurable regression in the paired loopback Team show samples. | [Record](../cli/worker-target-resolution-latency.md) |
| 2026-12-21 | Latency | Integrated staged opening | Adopted | The historical integrated candidate kept showing the roster without a two-second timeout. One opening missed each of the window and Team targets. | [Record](../cli/historical-picker-cost.md#integrated-staged-opening) |
| 2026-12-21 | Latency | Compare time to the first populated Picker overlay | Adopted | The final renderer stayed within the registered warmed overlay-opening tolerance in the local Herdr fixture. | [Record](../cli/pane/picker-overlay-opening.md) |
| 2026-12-21 | Latency | Display Picker windows before the Team view completes | Adopted | The staged read showed the Team roster without the two-second timeout in the live samples. | [Record](../cli/pane/picker-staged-opening.md) |
| 2026-12-21 | Latency | Measure TCP_NODELAY on routine HTTPS reads | Adopted | After deployment, the new CLI lowered p50 for all four reads against the same Server. The p90 result is inconclusive. | [Record](../cli/startup/tcp-nodelay-routine-reads.md) |
| 2026-12-19 | Latency | Qualify targetless held Task waits after integration | Adopted | Targetless waits used no Task refresh or per-Task RPC, and explicit waits retained the four-RPC immediate path and the drain budget. | [Record](../cli/task/open-task-wait-qualification.md) |
| 2026-12-16 | Diagnosis | Count the Formation entry calls for a coordinator announcement | Adopted | Both authorities used one connection and two shared-entry RPCs on SQLite and PostgreSQL. | [Record](../cli/message/coordinator-announcement-entry.md) |
| 2026-12-16 | Latency | Qualify five-second Task wait holds | Adopted | The candidate passed the registered gates, received approval, and was integrated and deployed. | [Record](../cli/task/held-task-wait-qualification.md) |
| 2026-12-16 | Diagnosis | Count connections and RPCs for seated Task close and cancel | Adopted | Both commands went from three connections and seven RPCs to one connection and two RPCs on SQLite and PostgreSQL. | [Record](../cli/task/seated-task-completion-entry.md) |
| 2026-12-16 | Latency | Use shared Formation entry for seated lists | Adopted | All three seated lists used one connection and two RPCs instead of three and seven. Their JSON outputs agreed. | [Record](../cli/team/seated-list-entry.md#results) |
| 2026-12-16 | Diagnosis | Count connections and RPCs for seated Team rename and close | Adopted | Seated Team rename and close each fell from three connections and seven RPCs to one connection and two RPCs. | [Record](../cli/team/seated-team-mutation-entry.md) |
| 2026-12-14 | Latency | Drain pending Task report pages before idle backoff | Adopted | The deterministic eight-target regression passes the five-second observation gate only with global pending-page tracking. | [Record](../cli/task/task-wait-backoff.md) |
| 2026-12-11 | Instructions | Return help and version before Tokio startup | Adopted | All presentation cases cleared 5% and their A/A p95, other cases stayed within the regression gate, and output and exits matched. | [Record](../cli/startup/cli-runtime-startup.md#trial-help-and-version) |
| 2026-12-11 | Instructions | One Tokio worker for short-lived commands | Adopted | Both targeted cases cleared their instruction gates with matched outputs and exits. Server and Worker retained their default runtime settings. | [Record](../cli/startup/cli-runtime-startup.md#trial-single-worker) |
| 2026-12-08 | Instructions | Share the parsed CLI message catalog | Adopted | Help and terminal diagnostics can share the parsed product catalog within an invocation. | [Record](../decisions/shared-cli-presentation-catalog.md) |

## Declined

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-27 | Latency | Keep eager clap command construction | Declined | The debug build's whole parsing interval was 0.559 ms median and 0.604 ms p95. The release construction interval was not measured. | [Record](../decisions/clap-command-construction.md) |
| 2026-12-24 | Latency | Seated reads through the managed Worker | Declined | Writing the first request immediately after connecting brought live p95 below 100 ms with the existing checks. An earlier tool shell could still supply a previous conversation ID after clear. | [Record](../cli/startup/managed-caller-read-latency.md) |
| Unknown | Wall | Standalone Rustls roots and plain HTTP client construction | Declined | Only the macOS client-construction case cleared the isolated screen. The observation did not establish faster CLI first output or justify changing transport verification for the release. | [Record](../decisions/cli-runtime-startup.md#trial-standalone-client) |

## On hold

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-28 | Diagnosis | Measure Formation write refusals during a caller observation gap | On hold | Persistent Prepare 503s reproduced 10-second refusals without Execute; restoring the same observation let both writes commit. The original incident lacks matching phase evidence. | [Record](../cli/formation-write-refusal-deadline.md) |
| 2026-12-27 | Diagnosis | Attribute intermittent everyday read latency | On hold | A 250 ms writer lock reproduced the Task-list tail. Two CPU workers, verified loopback TLS, and a small-Ledger restart did not reproduce the joint operational tails. | [Record](../cli/read-tail-attribution.md#isolated-contrasts) |
| 2026-12-27 | Diagnosis | Locate live everyday read delays by phase | On hold | Local caller verification dominated 54 of 80 live tails. Connection setup and post-connect response also dominated some calls, and client timing cannot identify a single cause. | [Record](../cli/read-tail-attribution.md#live-read-phase-timing) |
| 2026-12-27 | Diagnosis | Separate Worker window lookup waits and CPU | On hold | Verified 72 local lookups with two fresh foreground reads apiece. Overlapping requests repeated host reads, but the longest lookup was 14.445 ms and lock waits did not explain the operational tail. | [Record](../cli/read-tail-attribution.md#isolated-worker-window-lookups) |
| 2026-12-24 | Latency | Survey Message and Member latency after the command cutover | On hold | Successful command p95 stayed below 53 ms and idle Codex read-start p95 was 56.12 ms. Four prepared Message queries switched plans without a sustained slowdown. | [Record](../cli/message/message-and-member-latency-survey.md) |
| 2026-12-24 | Diagnosis | Locate Message write timeouts at the shared deadline | On hold | Controlled delays reproduced slow success and an unknown outcome. The original call had no Command ID to correlate with a request phase. | [Record](../cli/message/message-write-outcome-boundaries.md#results) |
| 2026-12-24 | Latency | Read Message placement Events with the seat lookup | On hold | The candidate removes four PostgreSQL exchanges per write and passes the macOS workspace check. Windows verification is pending. | [Record](../cli/message/write-placement-events.md#results) |
| 2026-12-24 | Latency | Count PostgreSQL and Server exchanges by CLI command | On hold | The baseline identifies repeated ledger reads and closure polling. Candidate changes have not been measured. | [Record](../cli/postgres-command-round-trips.md#results) |
| 2026-12-24 | Latency | Measure previously unmeasured CLI cutover commands | On hold | On the merged release, 31 isolated command paths had no red timings and six yellow timings. Agent launch and fresh Node registration remain unmeasured. | [Record](../cli/startup/cli-cutover-coverage.md) |
| 2026-12-24 | Latency | Baseline installed CLI command latency | On hold | The installed read and isolated write baseline is recorded. Interactive and service-manager routes still need comparable fixtures. | [Record](../cli/startup/command-latency-baseline.md) |
| 2026-12-24 | Latency | Write and setup latency after the Herdr transport change | On hold | Nine command forms have complete samples. Service timings are provisional pending a quiet host window. | [Record](../cli/startup/writes-latency.md) |
| 2026-12-24 | Latency | Recheck Task commands and window delivery latency | On hold | All normal Task cohorts were below the 100 ms p95 investigation threshold during the quiet window. | [Record](../cli/task/task-latency-recheck.md#results) |
| 2026-12-24 | Latency | Recheck prepared Task queries after the generic-plan switch | On hold | Four Task queries switched on execution six in auto mode and stayed below 0.11 ms p95 of execution time. | [Record](../cli/task/task-latency-recheck.md#prepared-statements) |
| 2026-12-24 | Latency | Installed Team, Node and local CLI latency | On hold | The 48 matched forms had one p95 slowdown and stayed under 100 ms; a separate missing-ID diagnostic reached 134 ms p95. | [Record](../cli/team/team-node-latency.md) |
| 2026-12-21 | Latency | Read latency before and after NODELAY | On hold | The isolated comparisons identified a transport interval and a separate history-size-dependent Member show cost. | [Record](../cli/historical-command-latency.md#read-latency-before-and-after-nodelay) |
| 2026-12-21 | Latency | Routine CLI history reuse | On hold | Five of six loaded commands cleared the recorded improvement threshold. Task list stayed inconclusive against A/A and a different loaded census could not finish. | [Record](../cli/historical-command-latency.md#routine-cli-history-reuse) |
| 2026-12-21 | Latency | Release boundary diagnostics | On hold | Native pickup and restart were measurable. An unconfirmed close, an omitted Report wake and an injected queue drop dominated distinct slow cases. | [Record](../cli/historical-command-latency.md#release-boundary-diagnostics) |
| 2026-12-21 | Latency | TLS and cold pool pressure | On hold | CPU offload helped a qualified cold-overlap cohort. Pool admission and a later connection-tail test limit what the result predicts. | [Record](../cli/historical-command-latency.md#tls-and-cold-pool-pressure) |
| 2026-12-21 | Latency | Cold large Team | On hold | All six release openings beat two seconds on the synthetic backends. The test-profile SQLite control still had timeout frames. | [Record](../cli/historical-picker-cost.md#cold-large-team) |
| 2026-12-21 | Size | Renderer cost screen | On hold | The historical recommendation kept the direct renderer. The widget fixture exchanged 17 nonblank lines for larger output and a longer build. | [Record](../cli/historical-picker-cost.md#renderer-cost-screen) |
| 2026-12-21 | Memory | Measure CLI processes started from agent windows | On hold | Thirty concurrent Task waits used 118.1–118.3 MiB proportional resident memory. The historical survey did not test a product change. | [Record](../cli/window-process-memory.md) |
| 2026-12-16 | Latency | Census of CLI command latency and ledger work | On hold | The census ranks the measured paths and identifies which grow with Team history. Candidate changes have not been tested. | [Record](../cli/startup/all-commands-census.md#results) |
| 2026-12-16 | Latency | Collect CLI census with only the range history probe | On hold | The first four cohorts completed, but the range probe missed histories from streaming reads. The expanded census supersedes these history counts. | [Record](../cli/startup/all-commands-census.md#range-only) |
| 2026-12-16 | Latency | Compare explicit and targetless Task wait reads | On hold | An immediate match used fewer reads, while idle wait decoded more rows and latency was not measured. | [Record](../cli/task/open-task-wait-cost.md) |
| 2026-12-15 | Latency | Attribute seated Formation and Message hot-path latency | On hold | The pinned CLI uses 15–20 PostgreSQL exchanges for the scoped Task and Team cases and 33–63 for Message. No optimization was tested. | [Record](../cli/task/formation-hot-path-latency.md#one-successful-invocation) |
| 2026-12-15 | Latency | Measure Report write to Task wait and body read | On hold | A report written just after a capped poll took about 4.98 seconds from write exit to wait exit. Progress and eight-target first-sweep cases took about 235 milliseconds. | [Record](../cli/task/formation-hot-path-latency.md#report-written-to-wait-return-and-body-access) |
| 2026-12-15 | Latency | Start the five-second Task wait hold with its first snapshot | On hold | The fixed-hold candidate passed the four idle count comparisons; the original latency tail gate remains unmeasured. | [Record](../cli/task/held-task-wait.md#fixed-hold-follow-up) |
| 2026-12-14 | Diagnosis | Preregister novice-agent help discovery trials | On hold | The pilot exposed missing guidance. Provider variation, sample bias and operating cost need a controlled comparison. | [Record](../cli/startup/help-discovery-trial.md#preregistration) |
| 2026-12-12 | Wall | Measure baseline Member Report CLI fixture duration | On hold | The passing runs establish a baseline; one run per backend cannot establish a backend difference. | [Record](../decisions/split-member-report-cli-fixture.md#baseline-timing-observation) |
| 2026-12-11 | Latency | Renewed-control and second-pass loopback CLI survey | On hold | The load bands differ and the optimized executable chooses its own runtime. This survey retains observations without attributing a wall-time change. | [Record](../cli/startup/cli-runtime-startup.md#trial-renewed-loopback) |
| Unknown | Diagnosis | Apple Silicon first-output diagnosis | On hold | Whole Member-path gap identifies where to investigate. Stacks cannot isolate waiting or attribute a wall-time saving. | [Record](../cli/startup/cli-runtime-startup.md#trial-apple-silicon-profile) |
| Unknown | Diagnosis | Shared Linux first-output diagnosis | On hold | The profiled cost and the elapsed-time gap have different boundaries. The fixture does not isolate a removable cost. | [Record](../cli/startup/cli-runtime-startup.md#trial-linux-profile) |
| Unknown | Latency | Initial CLI and loopback survey | On hold | The elapsed result was inside A/A variation. The Worker did not renew its lease, and the growing Assignment workload varied with run order. | [Record](../decisions/cli-runtime-startup.md#trial-initial-loopback) |

## In progress

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-28 | Latency | Screen everyday CLI commands before release | In progress | Measure the fixed release build against the everyday-command thresholds. | [Record](../cli/startup/everyday-release-latency.md) |

## Stopped

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-27 | Diagnosis | Qualify the everyday read diagnosis fixture | Stopped | Early runs lacked a verified Team-list caller or a valid connection-control sample, or failed before starting PostgreSQL-backed reads. | [Record](../cli/read-tail-attribution.md#earlier-fixture-attempts) |
| 2026-12-24 | Latency | Qualify the close and cancel latency fixture | Stopped | The first two reference pilots hit argument validation and delivery-admission guards before the normal completion path. | [Record](../cli/task/task-latency-recheck.md#pilots-and-stopped-cases) |
| 2026-12-21 | Wall | Writer release measurement stop | Stopped | Two first-arm attempts saw active compilers at the admission point. There were zero timed commands. | [Record](../cli/historical-command-latency.md#writer-release-measurement-stop) |
| 2026-12-16 | Latency | Start the initial CLI census database | Stopped | The unpacked PostgreSQL client could not link against the installed libpq. No timed command ran. | [Record](../cli/startup/all-commands-census.md#stopped-fixtures) |
| 2026-12-16 | Latency | Qualify the initial CLI census terminal fixture | Stopped | The disposable terminal assertion stopped the fixture after 25 warm-up commands. | [Record](../cli/startup/all-commands-census.md#stopped-fixtures) |
| 2026-12-15 | Latency | Keep a pending Task wait open through Server replacement | Stopped | A writer recorded the Result after replacement, but the existing waiter exited with team_actor_required. A fresh Task read recovered the body. | [Record](../cli/task/formation-hot-path-latency.md#stopped-pending-wait-replacement) |
| 2026-12-15 | Latency | Hold Task wait in the Server and return the matching Report body | Stopped | One idle Task increased from 7 to 9 batch RPCs and from 39 to 47 SQL exchanges in 15 seconds. | [Record](../cli/task/held-task-wait.md#original-implementation) |
| Unknown | Instructions | First stage 1 warm-up | Stopped | Different executable filenames changed the clap usage text. | [Record](../cli/startup/cli-runtime-startup.md#trial-stage-1-warm-up) |

## Revisit conditions

- **Measure Formation write refusals during a caller observation gap** — Match an operational refusal to its command, stage, and diagnostic before changing the wait. ([Record](../cli/formation-write-refusal-deadline.md))
- **Attribute intermittent everyday read latency** — At 100 ms p95, capture matching per-request waits and replay rows, then require a 20 ms p95 shift beyond A/A. ([Record](../cli/read-tail-attribution.md#isolated-contrasts))
- **Qualify the everyday read diagnosis fixture** — Use a fixed coordinator seat, authenticated disposable database readiness, and a verified TLS handshake, as in the completed run. ([Record](../cli/read-tail-attribution.md#earlier-fixture-attempts))
- **Locate live everyday read delays by phase** — Repeat in the earlier load range and distinguish local Worker reply time from caller scheduling before changing verification. ([Record](../cli/read-tail-attribution.md#live-read-phase-timing))
- **Separate Worker window lookup waits and CPU** — Correlate repeated foreground reads and background scans with slow requests at a matching load before changing the verification path. ([Record](../cli/read-tail-attribution.md#isolated-worker-window-lookups))
- **Keep eager clap command construction** — Reopen if a release probe of azami --json member show measures median eager construction at or above 1 ms. Require byte-for-byte English and Japanese help, diagnostics, and command inventory before adopting defer. ([Record](../decisions/clap-command-construction.md))
- **Survey Message and Member latency after the command cutover** — Repeat the seated reads, restored PostgreSQL writes and owned delivery under the same or a recorded busier workload if any successful p95 reaches 100 ms. ([Record](../cli/message/message-and-member-latency-survey.md))
- **Locate Message write timeouts at the shared deadline** — A later incident has a Command ID and phase evidence from the original invocation. ([Record](../cli/message/message-write-outcome-boundaries.md#results))
- **Read Message placement Events with the seat lookup** — Run the Windows workspace check on the boxed implementation before integration. Compare wall time again only if it shows a consistent paired change. ([Record](../cli/message/write-placement-events.md#results))
- **Count PostgreSQL and Server exchanges by CLI command** — Measure the same seated and Operator command cases after changing closure notice completion or seating entry. Compare PostgreSQL exchanges and response correctness before elapsed time. ([Record](../cli/postgres-command-round-trips.md#results))
- **Measure previously unmeasured CLI cutover commands** — Repeat with a disposable provider login profile or isolated native trust for first-time Node registration. ([Record](../cli/startup/cli-cutover-coverage.md))
- **Baseline installed CLI command latency** — Use equivalent authorization and isolated provider or service-manager fixtures for the open coverage rows. Rerun the measured forms unchanged after the CLI cleanup. ([Record](../cli/startup/command-latency-baseline.md))
- **Seated reads through the managed Worker** — Reopen when serial Herdr requests are again a material component of measured live command latency. ([Record](../cli/startup/managed-caller-read-latency.md))
- **Write and setup latency after the Herdr transport change** — Finish at least ten warm samples per service form in a quiet host window, then use the same fixture for any change to a measured wait. ([Record](../cli/startup/writes-latency.md))
- **Recheck Task commands and window delivery latency** — Repeat matched live reads, isolated writes, and delivery stages when a normal Task cohort returns to 100 ms p95. ([Record](../cli/task/task-latency-recheck.md#results))
- **Recheck prepared Task queries after the generic-plan switch** — Repeat with the same statement and parameter shape when Task planning or execution takes a material part of invocation time. ([Record](../cli/task/task-latency-recheck.md#prepared-statements))
- **Qualify the close and cancel latency fixture** — Use supported flags and confirm the original delivery Receipt before timing normal Task completion. ([Record](../cli/task/task-latency-recheck.md#pilots-and-stopped-cases))
- **Installed Team, Node and local CLI latency** — Use the same installed command, fixture and thresholds after a candidate change. ([Record](../cli/team/team-node-latency.md))
- **Read latency before and after NODELAY** — Measure the installed transport and the explicit and implicit forms on matched Team sizes. ([Record](../cli/historical-command-latency.md#read-latency-before-and-after-nodelay))
- **Routine CLI history reuse** — Repeat the six-command crossover under isolated load and preserve SQL and Event counts alongside latency. ([Record](../cli/historical-command-latency.md#routine-cli-history-reuse))
- **Writer release measurement stop** — Measure the release candidate again under the original quiet-host gate, and keep an A/A arm before comparing. ([Record](../cli/historical-command-latency.md#writer-release-measurement-stop))
- **Release boundary diagnostics** — Repeat the affected routes independently with matched receipts and timeout classifications. Keep fixture capture separate from model attention. ([Record](../cli/historical-command-latency.md#release-boundary-diagnostics))
- **TLS and cold pool pressure** — Measure the deployed build with the same cold readers and writer overlap. Separate handshake, pool entry, replay and writer acquisition. ([Record](../cli/historical-command-latency.md#tls-and-cold-pool-pressure))
- **Cold large Team** — Repeat at the same history size in the intended deployment profile and keep actual timeout frames in the sample. ([Record](../cli/historical-picker-cost.md#cold-large-team))
- **Renderer cost screen** — Revisit when the widget replaces enough real code or enables a needed interaction. Compare equal rendering behavior and clean builds. ([Record](../cli/historical-picker-cost.md#renderer-cost-screen))
- **Measure CLI processes started from agent windows** — Compare the same number of coordinator windows with and without routine held waits. Keep explicit read and recovery available and verify delivery of every Report. ([Record](../cli/window-process-memory.md))
- **Census of CLI command latency and ledger work** — Compare a shared entry or fewer full-history replays with the same command cases and sealed baseline cohorts. Keep the authorization and commit checks. ([Record](../cli/startup/all-commands-census.md#results))
- **Start the initial CLI census database** — Repeat the 5,900-Event qualification with a working compatible PostgreSQL client and verify successful seeding. ([Record](../cli/startup/all-commands-census.md#stopped-fixtures))
- **Qualify the initial CLI census terminal fixture** — Repeat the same 5,900-Event fixture with its own disposable PTY and verify Worker pairing exits successfully without exposing its input or output. ([Record](../cli/startup/all-commands-census.md#stopped-fixtures))
- **Collect CLI census with only the range history probe** — Use the expanded history probes and compare the same command cases. The range-only cohort is retained for its original timings and other counts. ([Record](../cli/startup/all-commands-census.md#range-only))
- **Compare explicit and targetless Task wait reads** — Repeat the same fixture after sharing the initial idle snapshot with the held read and add commit-to-body latency samples. ([Record](../cli/task/open-task-wait-cost.md))
- **Attribute seated Formation and Message hot-path latency** — Preregister one change at a time. On matched scoped CLI fixtures require the predicted count reduction and a paired wall-time gain larger than A/A variation without changing authority or results. ([Record](../cli/task/formation-hot-path-latency.md#one-successful-invocation))
- **Measure Report write to Task wait and body read** — Use the same writer and wait phases to compare an interval candidate against A/A and count total RPC and SQL work under multiple concurrent waiters. ([Record](../cli/task/formation-hot-path-latency.md#report-written-to-wait-return-and-body-access))
- **Keep a pending Task wait open through Server replacement** — First reproduce with an already-open reader and previously empty poll; verify authenticated issuer-change requalification and zero lost or duplicate effects before restarting timing. ([Record](../cli/task/formation-hot-path-latency.md#stopped-pending-wait-replacement))
- **Hold Task wait in the Server and return the matching Report body** — Repeat the same idle workload without the duplicate startup and deadline reads, then qualify latency and CPU. ([Record](../cli/task/held-task-wait.md#original-implementation))
- **Start the five-second Task wait hold with its first snapshot** — Run the registered ten-pair latency and CPU qualification with the same bounds and authority checks. ([Record](../cli/task/held-task-wait.md#fixed-hold-follow-up))
- **Preregister novice-agent help discovery trials** — When help navigation changes, pin both binaries and the rubric, validate isolation and run the capped A/A and A/B pairs. ([Record](../cli/startup/help-discovery-trial.md#preregistration))
- **Measure baseline Member Report CLI fixture duration** — Repeat the same Member Report selectors on both backends under matched conditions and establish A/A spread. Measure the deadline and replacement phases separately while preserving the test inventory and fault assertions. ([Record](../decisions/split-member-report-cli-fixture.md#baseline-timing-observation))
- **Renewed-control and second-pass loopback CLI survey** — Repeat fixed CLI inputs with matched load and verified periodic renewals. For config explain and picker, hold outputs and ordering constant and isolate each path before choosing a candidate. No numeric cutoff for these follow-ups was recorded. ([Record](../cli/startup/cli-runtime-startup.md#trial-renewed-loopback))
- **First stage 1 warm-up** — Give both binaries the filename `azami` in separate directories, and repeat the same help/version inputs. Require byte-identical output and exit before timing. The recorded retrial used this condition. ([Record](../cli/startup/cli-runtime-startup.md#trial-stage-1-warm-up))
- **Apple Silicon first-output diagnosis** — Use the same two-pane fixture and fixed output with separate measurements for observation, credential exchange, negotiation, and read. Revisit only for a reproducible first-output wall-time effect with the same verification behavior. No numeric cutoff was recorded. ([Record](../cli/startup/cli-runtime-startup.md#trial-apple-silicon-profile))
- **Shared Linux first-output diagnosis** — Repeat the fixed CLI and two-pane fixture under matched load with separate wall and CPU measures. Isolate Member exchange or clap/Fluent construction and require a reproducible first-output effect with unchanged output and verification. No numeric cutoff was recorded. ([Record](../cli/startup/cli-runtime-startup.md#trial-linux-profile))
- **Initial CLI and loopback survey** — Repeat the fixed help and Formation fixture with verified periodic Worker renewals and matched load. Compare paired first-output time against its A/A p95. For Assignment and read replay, hold history length constant and isolate request RTT before setting an optimization threshold. No numeric cutoff for those follow-ups was recorded. ([Record](../decisions/cli-runtime-startup.md#trial-initial-loopback))
- **Standalone Rustls roots and plain HTTP client construction** — Repeat the locked root-store and client-construction harness with the same allocation and timing boundaries. Revisit only if the first-construction saving meets both preregistered tests (at least 5 µs and above A/A p95) and a paired CLI first-output comparison with fixed inputs shows a repeatable wall-time effect while preserving HTTPS verification, origin validation, and redirect handling. ([Record](../decisions/cli-runtime-startup.md#trial-standalone-client))
