# Server experiments

Experiments for `apps/server` and its interfaces with Workers.

[Experiment guide](../README.md) · [Improvements index](../improvements/README.md)

## Records

- [Everyday Server after writer history reuse](everyday-writer-history-reuse.md)
- [Fixed waits in Server delivery and report reads](fixed-wait-survey.md)
- [Idle Delivery recovery cost](idle-delivery-recovery-cost.md)
- [PostgreSQL CLI smoke timeout during input abandonment](postgresql-cli-smoke-input-abandonment-timeout.md)
- [Report recovery across Server replacement](report-recovery-deadline.md)
- [Server and storage latency census](server-storage-latency.md)
- [Server replacement drain](server-replacement-drain.md)
- [SQLite server startup baseline](sqlite-startup-baseline.md)
- [SQLite startup deadline under contention](sqlite-startup-deadline-under-contention.md)
- [Team close notice waiting and Worker reconnects](team-close-notice-wait.md)
- [Server projection of Worker observations](worker-observation-projection.md)

<!-- Generated topic decisions -->

## Adopted

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-24 | Latency | Keep Team close notices available during Worker reconnect | Adopted | PostgreSQL 19 median close times were 48.923 ms without a live recipient connection, 167.081 ms for a subscribed recipient, and 172.398 ms during controlled resubscription. Reconnected recipients confirmed the notice before End. | [Record](../server/team-close-notice-wait.md#postgresql-19-reconnect-results) |
| 2026-12-21 | Latency | Accept eight Tasks on one Worker subscription | Adopted | Eight initial offers in all three pairs; median simulated handoff wait fell from 14.07 s to 28.56 ms. | [Record](../server/eight-task-worker-burst.md) |
| 2026-12-21 | Latency | Resume the ninth through twelfth Tasks on capacity release | Adopted | All four overflow offers skipped scheduled recovery in each pair; median simulated handoff wait fell from 8.06 s to 45.39 ms. | [Record](../server/eight-task-worker-burst.md#capacity-wake-twelve-tasks) |
| 2026-12-21 | Latency | Preserve same-window capacity order on reconnect | Adopted | The former stream checked the second Task first; the candidate reoffers the first Task before the second and shows no consistent burst regression. | [Record](../server/eight-task-worker-burst.md#capacity-order-reconnect) |
| 2026-12-21 | Latency | Measure Task writer cost with a long shared-window Team | Adopted | With no peer deferral, history fell from 2,004 to 2 rows and median writer time from 21.76 to 1.31 ms; a historical deferral still reads the peer. | [Record](../server/eight-task-worker-burst.md#shared-window-writer-time) |
| 2026-12-21 | Latency | Skip the Team close wait without recipient subscriptions | Adopted | With no recipient subscription, the Ledger gap fell from 5,003–5,005 ms to 2–3 ms across nine samples per build. A subscribed recipient retained the existing wait. | [Record](../server/team-close-notice-wait.md#results-for-skipping-the-unsubscribed-wait) |
| 2026-12-21 | Latency | Attribute Worker admission waits to seated-window reads | Adopted | Skipping the seat read for unchanged Snapshots cut paired admission-wait p95 by 9.23–9.53 ms, beyond the 1.04 ms A/A spread. | [Record](../server/worker-observation-admission.md) |
| 2026-12-20 | Latency | Measure the everyday direct delivery migration with 80,000 Events | Adopted | PostgreSQL 19 preserved the 0015 history and backfilled all 1,000 current seats in each 80,000-Event sample. | [Record](../server/everyday-direct-migration.md) |
| 2026-12-20 | Latency | Observe slow Ledger writes before and after writer history reuse | Adopted | Writer waits and holds longer than one second fell from 8.76 to 1.05 per minute after startup. They did not disappear. | [Record](../server/everyday-writer-history-reuse.md#slow-writes) |
| 2026-12-20 | Diagnosis | Avoid replaying an unchanged Team while a reoffer waits for admission | Adopted | Unchanged reoffer polling loaded zero full histories on both backends, down from 63 per simulated minute. | [Record](../server/reoffer-admission-wait-replay.md) |
| 2026-12-15 | Latency | Qualify Server replacement after ordering command drain | Adopted | All four same-revision replacements completed 67 operations with zero failures, duplicate or missing effects, or manual recovery. | [Record](../server/develop-server-swap-stage-one.md#ordered-drain-qualification) |
| 2026-12-15 | Latency | Check reconnect and readiness gates in a TLS Server swap | Adopted | Both drain regressions passed and the isolated TLS replacement completed all 67 operations without failure, duplication, missing effects, or manual recovery. | [Record](../server/develop-server-swap-stage-one.md#drain-gaps-tls) |
| 2026-12-12 | Diagnosis | Return SQLite startup timeouts without waiting for busy handler restoration | Adopted | A gate on the SQLite worker reproduced a second wait after the timeout was known. Discard the affected connection instead of waiting for its original busy handler to be restored. | [Record](../server/sqlite-startup-deadline-under-contention.md#trial-sqlite-timeout-cleanup) |
| 2026-12-11 | Latency | Shorten the request drain during server replacement | Adopted | The open API subscription consumed the previous nine-second grace. Two seconds cleared the paired acceptance threshold, and Delivery, Receipt, and Report recovery checks passed on both databases. The experiment records the initial PostgreSQL Report timeout. | [Record](../decisions/server-request-drain.md) |

## Declined

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-24 | Latency | Measure Message input with retained history and pending recovery notices | Declined | With 20,000 Events and 64 pending notices, CLI-to-input p95 rose by 37 ms on SQLite and fell by 40 ms on PostgreSQL 19. Neither reached the preregistered 50 ms regression threshold. | [Record](../server/quick-message-delivery.md#results) |
| 2026-12-21 | Latency | Eight-offer burst | Declined | The historical proposal moved the shared boundary to the ninth eligible offer. That decision belongs to this trial. The pinned develop uses eight stream slots with later recovery work. | [Record](../server/historical-recovery-and-concurrency.md#eight-offer-burst) |
| 2026-12-21 | Latency | Message notice overlap | Declined | Immediate notice wake did not qualify under busy-worker overlap in the historical fixture. The Ready wake trial has its own decision. | [Record](../server/historical-recovery-and-concurrency.md#message-notice-overlap) |
| 2026-12-21 | Diagnosis | Explain the close delay without a delivery subscription | Declined | The existing closure contract gives windows a bounded chance to receive advance notice, and ordinary dispatch loses its recipient seats after Close. | [Record](../server/team-close-notice-wait.md) |

## On hold

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-24 | Latency | Survey PostgreSQL statements and Server and Worker lifecycle costs | On hold | Consecutive Worker cuts reached 2,008.9 ms p95 because retry wait reached 2,000 ms. Qualified SQL plans stayed below 2 ms p95. | [Record](../server/server-storage-latency.md) |
| 2026-12-21 | Wall | Measure the direct Report upgrade on a retained PostgreSQL Ledger | On hold | Migration held writers for at most 2.892 ms in the three observed lock samples. The retained deployment decision is pending approval. | [Record](../server/direct-report-migration.md) |
| 2026-12-21 | Latency | Baseline six everyday read commands against the central Server | On hold | Medians ranged from 0.89 to 2.65 seconds, while process startup, network and TLS together took about 25 ms. No candidate was compared. | [Record](../server/everyday-writer-history-reuse.md#read-commands) |
| 2026-12-21 | Memory | Measure exact Event vector capacity in the Linux Server | On hold | Warm RSS fell 22.77–24.44 MiB in both Linux pairs, beyond the 1.43 MiB baseline width. Recommend integration. | [Record](../server/exact-history-capacity.md#memory) |
| 2026-12-21 | Latency | Compare cold and warm reads with exact Event vector capacity | On hold | Cold and warm read-time differences stayed inside the baseline width and the response bytes matched. | [Record](../server/exact-history-capacity.md#reads) |
| 2026-12-21 | Diagnosis | Measure fixed waits in Server delivery and report reads | On hold | Four recovery intervals follow fixed timers. The five-second open report hold also accepts Reports from future Tasks by contract. | [Record](../server/fixed-wait-survey.md#results) |
| 2026-12-21 | Latency | Wake eligible recovery and Message offers between scans | On hold | The Ready result wake is retained. Review found a Worker capacity issue in accelerated notices and required one bounded, registration-ordered recovery scan. | [Record](../server/fixed-wait-survey.md#linux-wake-comparison) |
| 2026-12-21 | Latency | Wake a committed first Message notice through the Worker | On hold | Median write to provider input fell from 929.5 to 51.5 ms. The pacing change waits for Worker capacity accounting. | [Record](../server/fixed-wait-survey.md#first-message-through-the-worker) |
| 2026-12-21 | Wall | PostgreSQL retained Ledger round trip | On hold | The retained-Ledger rehearsal passed the payload and rollback checks. It is historical evidence and does not establish an approved upgrade path. | [Record](../server/historical-postgres-retained-ledger.md#postgres-retained-ledger-round-trip) |
| 2026-12-21 | Latency | Heartbeat window rows | On hold | The row prototype changed read work but failed the paired p95 and CPU criteria. The separately adopted omission of unchanged seat reads remains independent. | [Record](../server/historical-recovery-and-concurrency.md#heartbeat-window-rows) |
| 2026-12-21 | Diagnosis | Shared-entry parallel failures | On hold | The diagnostic runs passed without reproducing either symptom. The initiating I/O error and the missing acknowledgement stage remain undetermined. | [Record](../server/historical-recovery-and-concurrency.md#shared-entry-parallel-failures) |
| 2026-12-21 | Memory | Writer probe follow-up | On hold | The diagnostic writer candidate reduced anonymous RSS in both orders with matching write totals. Deployment memory attribution is still open. | [Record](../server/historical-server-memory.md#writer-probe-follow-up) |
| 2026-12-21 | Memory | Deployed RSS and pool | On hold | Process and cgroup observations show anonymous growth. The deployed readings do not identify its owners. | [Record](../server/historical-server-memory.md#deployed-rss-and-pool) |
| 2026-12-21 | Memory | Load and allocator retention | On hold | A smaller glibc trim threshold reduced retained memory within the observed default read-p95 range. Writer history reuse also reduced retained memory in a separate screen. | [Record](../server/historical-server-memory.md#load-and-allocator-retention) |
| 2026-12-21 | Memory | History overlap and residency | On hold | Cold overlap increased peak RSS and rereads. The same-size warmed cohort did far less additional allocation. | [Record](../server/historical-server-memory.md#history-overlap-and-residency) |
| 2026-12-21 | Memory | Reconnect and history owners | On hold | Releasing warmed history and then trimming removed approximately 81 MiB in the first fixture. Reconnect overlap must be controlled in any deployment forecast. | [Record](../server/historical-server-memory.md#reconnect-and-history-owners) |
| 2026-12-21 | Memory | Retained state and agent cost | On hold | The probes quantify selected allocations and agent input. They leave the overall deployment-memory attribution open. | [Record](../server/historical-server-memory.md#retained-state-and-agent-cost) |
| 2026-12-21 | Memory | Calibrate retained Ledger history weight against live allocations | On hold | Two text weights plus one Event slot cover observed live allocations. The 93,000-Event regression warms all 29 Teams without repeated full reads. | [Record](../server/history-weight.md) |
| 2026-12-20 | Latency | Discover deferred Tasks with an evidence index | On hold | The initial candidate scheduled all 16 samples in 10–31 ms. Review found that a fenced reoffer history read could still delay dispatch. | [Record](../server/deferred-recovery-index.md#recovery-schedule-latency) |
| 2026-12-20 | Latency | Repeat recovery schedule timing after dispatch review | On hold | The reviewed candidate scheduled all 16 samples in 10–22 ms. Integration and deployment are pending. | [Record](../server/deferred-recovery-index.md#recovery-dispatch-review) |
| 2026-12-20 | Latency | Verify schedule timing with independent recovery jobs | On hold | The independent recovery candidate scheduled all 16 samples in 10–31 ms. Integration and deployment are pending. | [Record](../server/deferred-recovery-index.md#independent-recovery-jobs) |
| 2026-12-20 | Wall | Measure writer lock during deferred recovery index creation | On hold | The synthetic lock measurements completed on both backends. Deployment timing depends on a rehearsal with a representative copy. | [Record](../server/deferred-recovery-index.md#index-build-while-writes-are-stopped) |
| 2026-12-20 | Diagnosis | Deferred Task discovery after Worker reconnects | On hold | Short Worker generations prevented discovery in the larger histories. No product change was evaluated. | [Record](../server/deferred-recovery-scan.md) |
| 2026-12-18 | Latency | Observe Member reads during a Server replacement | On hold | One Server-only replacement completed every read. The trial did not exercise writes, Worker-only replacement, or fallback. | [Record](../server/operational-replacement-acceptance.md#results) |
| 2026-12-18 | Diagnosis | Qualify independent Server and managed Worker replacements | On hold | Cycle 1 had a Worker-window read failure. Cycle 2 had no read failures, with required operational effects and fallback still unobserved. | [Record](../server/operational-replacement-acceptance.md#preregistration) |
| 2026-12-15 | Latency | Replace a development Server under active PostgreSQL work | On hold | Cold replacement preserved acknowledged effects but surfaced command failures and barred rollback to the old reader. | [Record](../server/develop-server-swap.md) |
| 2026-12-14 | Diagnosis | Diagnose reader expiry after slow SQL | On hold | The logs leave transaction attribution and the reported container exit unverified. | [Record](../server/ledger-reader-expiry-incident.md#preregistration) |
| 2026-12-12 | CPU | Six-second idle SQLite subscription cross-check | On hold | The SQLite cross-check shows the additional statements with empty ledgers, but cannot resolve a CPU delta. | [Record](../server/idle-delivery-recovery-cost.md#trial-sqlite-cross-check) |
| 2026-12-12 | CPU | Primary Linux idle Delivery recovery cost cohorts | On hold | Deferred before timing because the required load conditions were unavailable. | [Record](../server/idle-delivery-recovery-cost.md#trial-linux-idle-cost) |
| 2026-12-12 | Latency | Paired lost-reply recovery with SQLite on macOS | On hold | Both invocations recovered the same Report. One pair is insufficient to characterize variance, even though the observed delta is below 100 ms. | [Record](../server/report-recovery-deadline.md#trial-sqlite-lost-reply) |
| 2026-12-12 | Latency | Primary Linux lost-Report reply recovery cohorts | On hold | Deferred before timing due to host load. | [Record](../server/report-recovery-deadline.md#trial-linux-report-recovery) |
| 2026-12-12 | Diagnosis | Diagnose the hosted SQLite additive-startup watchdog | On hold | The hosted watchdog expired and the log has no phase timings to identify the pending operation. | [Record](../server/sqlite-startup-deadline-under-contention.md#trial-hosted-sqlite-watchdog) |

## In progress

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-15 | Latency | Screen client recovery during a development Server handoff | In progress | Check the first client-only change against the previous 66-operation replacement screen. | [Record](../server/develop-server-swap-stage-one.md) |

## Stopped

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-21 | Latency | Compare recovery wakes using a shared Cargo build target | Stopped | Both copied test executables had the same SHA-256. Warm-up stopped before the comparison cohorts. | [Record](../server/fixed-wait-survey.md#stopped-shared-target-attempt) |
| 2026-12-21 | Latency | Warm the recovery wake comparison on macOS | Stopped | The Linux comparison acquired its slot. The macOS contingency stopped during its first warm-up. | [Record](../server/fixed-wait-survey.md#stopped-macos-warm-up) |
| 2026-12-21 | Latency | Start the first Message fixture through the Bun shim | Stopped | The scripted provider did not accept warm-up input before the fixture deadline. No intervals were recorded. | [Record](../server/fixed-wait-survey.md#first-message-through-the-worker) |
| 2026-12-20 | Latency | Time a recovery subscription without the full native capability set | Stopped | The fixture omitted the Receipt capability. The Server did not open the recovery stream, so the samples cannot compare discovery speed. | [Record](../server/deferred-recovery-index.md#invalid-attempts) |
| 2026-12-20 | Diagnosis | Prepare file-backed deferred recovery samples | Stopped | The first fixture exited before collecting samples because the SQLite file URL was incomplete. | [Record](../server/deferred-recovery-scan.md#invalid-file-url) |
| 2026-12-15 | Latency | Qualify command recovery with 67-operation Server swaps | Stopped | Three local samples passed. The isolated TLS runner stopped before its workload because PostgreSQL Server executables were absent. | [Record](../server/develop-server-swap-stage-one.md#67-operation-qualification) |
| 2026-12-15 | Latency | Run the isolated TLS Server replacement sample | Stopped | The isolated HTTPS workload stopped after one sample with three Member credential refusals during replacement. | [Record](../server/develop-server-swap-stage-one.md#isolated-tls-resume) |
| 2026-12-15 | Latency | Verify seat discovery recovery in repeated TLS swaps | Stopped | The first updated TLS sample still had four failed commands during the old Server drain. | [Record](../server/develop-server-swap-stage-one.md#tls-seat-discovery-repeat) |

## Unmeasurable

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-12 | CPU | Initial six-second idle SQLite collection | Unmeasurable | An observation without a matched output marker could not enter the comparison. | [Record](../server/idle-delivery-recovery-cost.md#trial-initial-collection) |
| 2026-12-12 | Latency | Initial macOS SQLite lost-reply collection | Unmeasurable | A successful CLI exit did not establish an observed timing boundary. | [Record](../server/report-recovery-deadline.md#trial-initial-lost-reply) |

## Revisit conditions

- **Measure Message input with retained history and pending recovery notices** — Repeat on the same direct Message path with a measured overlapping cold replay or active due Task or cancellation work. Require a regression and a candidate gain of at least 50 ms at p95 beyond A/A variation. ([Record](../server/quick-message-delivery.md#results))
- **Survey PostgreSQL statements and Server and Worker lifecycle costs** — Replay the first-cut and consecutive-cut PostgreSQL fixtures with a bounded early-probe candidate, verify attempt counts under unavailable Servers, and run the affected write forms with their transaction prerequisites. ([Record](../server/server-storage-latency.md))
- **Measure the direct Report upgrade on a retained PostgreSQL Ledger** — Repeat with representative delivery counts and a competing writer if the Ledger or DDL changes. ([Record](../server/direct-report-migration.md))
- **Baseline six everyday read commands against the central Server** — Repeat the same six commands against a Server that reuses committed history for reads, keep the raw samples, and compare medians with A/A spread. ([Record](../server/everyday-writer-history-reuse.md#read-commands))
- **Measure exact Event vector capacity in the Linux Server** — Repeat the paired fixture on a representative Event mix if effects are within baseline variation. ([Record](../server/exact-history-capacity.md#memory))
- **Compare cold and warm reads with exact Event vector capacity** — Repeat the matched read workload if ordinary latency variation obscures the result. ([Record](../server/exact-history-capacity.md#reads))
- **Measure fixed waits in Server delivery and report reads** — Repeat the same SQLite fixtures with five samples per case after changing a wake or terminal-state condition. ([Record](../server/fixed-wait-survey.md#results))
- **Compare recovery wakes using a shared Cargo build target** — Repeat the same fixture with distinct build targets and verify both binary identity and test inventory before timing. ([Record](../server/fixed-wait-survey.md#stopped-shared-target-attempt))
- **Warm the recovery wake comparison on macOS** — Repeat the full paired SQLite workload on macOS if platform-dependent timing needs to be established. ([Record](../server/fixed-wait-survey.md#stopped-macos-warm-up))
- **Wake eligible recovery and Message offers between scans** — Recheck the recovery timings after preserving scan order and retest notices after adding Worker capacity accounting. ([Record](../server/fixed-wait-survey.md#linux-wake-comparison))
- **Wake a committed first Message notice through the Worker** — Repeat the fixture after constraining notice offers to available Worker slots and confirm at least four pending notices do not cause capacity retries. ([Record](../server/fixed-wait-survey.md#first-message-through-the-worker))
- **Start the first Message fixture through the Bun shim** — Run both arms with the actual Bun executable, which succeeded in the subsequent matched comparison. ([Record](../server/fixed-wait-survey.md#first-message-through-the-worker))
- **PostgreSQL retained Ledger round trip** — For any retained-Ledger rollout, preregister its own schema identifiers and repeat backup, rollback, and restart checks on the actual pair. ([Record](../server/historical-postgres-retained-ledger.md#postgres-retained-ledger-round-trip))
- **Eight-offer burst** — Not recorded ([Record](../server/historical-recovery-and-concurrency.md#eight-offer-burst))
- **Message notice overlap** — Not recorded ([Record](../server/historical-recovery-and-concurrency.md#message-notice-overlap))
- **Heartbeat window rows** — Repeat with more occupied windows per Node or representative pool contention under the same thresholds. ([Record](../server/historical-recovery-and-concurrency.md#heartbeat-window-rows))
- **Shared-entry parallel failures** — If either recurs, preserve Server stdout at shutdown and timestamps from Receipt arrival through durable acknowledgement. ([Record](../server/historical-recovery-and-concurrency.md#shared-entry-parallel-failures))
- **Writer probe follow-up** — Repeat identical mixed work with the same history and write counts on a deployed-equivalent release build. Compare anonymous RSS and read and write latency. ([Record](../server/historical-server-memory.md#writer-probe-follow-up))
- **Deployed RSS and pool** — Collect matched process ages, private anonymous memory, and isolated owner-release measurements before making a deployment estimate. ([Record](../server/historical-server-memory.md#deployed-rss-and-pool))
- **Load and allocator retention** — Repeat paired mixed work on the same revision and report warm, peak and idle anonymous RSS together with p50 and p95. ([Record](../server/historical-server-memory.md#load-and-allocator-retention))
- **History overlap and residency** — Pair cold and warm arms and measure writer and pool acquisition independently from decoding. ([Record](../server/historical-server-memory.md#history-overlap-and-residency))
- **Reconnect and history owners** — Observe the same deployed revision for multiple days and pair an isolated reconnect under the same load. ([Record](../server/historical-server-memory.md#reconnect-and-history-owners))
- **Retained state and agent cost** — Compare identical workflow inputs and report RSS separately from allocated bytes, socket traffic, and retained database bytes. ([Record](../server/historical-server-memory.md#retained-state-and-agent-cost))
- **Calibrate retained Ledger history weight against live allocations** — Repeat with a dedicated disposable fixture matching the live Event mix and text-length distribution. ([Record](../server/history-weight.md))
- **Explain the close delay without a delivery subscription** — Repeat the same Operator close and original Command ID in a disposable Ledger. Reopen timeout attribution if exit 9 occurs without a reply drop, or reconsider the ordering if post-close handoff is required and verified after seat removal. ([Record](../server/team-close-notice-wait.md))
- **Discover deferred Tasks with an evidence index** — Repeat the same two- and 15-second reconnect cohorts if schedule latency reaches two seconds on either backend. ([Record](../server/deferred-recovery-index.md#recovery-schedule-latency))
- **Repeat recovery schedule timing after dispatch review** — Repeat both reconnect cohorts if schedule latency reaches two seconds, or if a trial misses an inherited check or fenced reoffer. ([Record](../server/deferred-recovery-index.md#recovery-dispatch-review))
- **Verify schedule timing with independent recovery jobs** — Repeat both reconnect cohorts if schedule latency reaches two seconds, or if a blocked recovery job delays the other jobs. ([Record](../server/deferred-recovery-index.md#independent-recovery-jobs))
- **Measure writer lock during deferred recovery index creation** — Run the explicit migration against a copy of the intended Ledger with writers stopped. Require the full operation to fit the maintenance window before scheduling deployment. ([Record](../server/deferred-recovery-index.md#index-build-while-writes-are-stopped))
- **Time a recovery subscription without the full native capability set** — For the same 3,000-entry fixture, advertise the complete native capability set and run the recovery subscription in both revisions with identical reconnect intervals. ([Record](../server/deferred-recovery-index.md#invalid-attempts))
- **Deferred Task discovery after Worker reconnects** — Repeat this fixture with direct deferred-candidate lookup. Require the target to enter the schedule before a two-second reconnect at 3,000 completed registrations and verify exactly one fenced successor under concurrent recovery. ([Record](../server/deferred-recovery-scan.md))
- **Prepare file-backed deferred recovery samples** — Open the disposable SQLite file with create enabled, then repeat the registered recovery scan. ([Record](../server/deferred-recovery-scan.md#invalid-file-url))
- **Observe Member reads during a Server replacement** — Repeat with paired Server-only and Worker-only windows and compare effects and Receipts by identity. ([Record](../server/operational-replacement-acceptance.md#results))
- **Qualify independent Server and managed Worker replacements** — Record two complete passing pairs after the Worker-read fix, including both Receipt boundaries and a verified fallback. ([Record](../server/operational-replacement-acceptance.md#preregistration))
- **Qualify command recovery with 67-operation Server swaps** — Provide PostgreSQL 19 in disposable storage and run the registered 67-operation HTTPS sample with zero failed operations, duplicate or missing effects, and manual recovery. ([Record](../server/develop-server-swap-stage-one.md#67-operation-qualification))
- **Run the isolated TLS Server replacement sample** — Instrument the preparation and dispatch boundaries to identify the refusals, then rerun the same 67-operation HTTPS workload with zero failed operations, duplicate or missing effects, and manual recovery. ([Record](../server/develop-server-swap-stage-one.md#isolated-tls-resume))
- **Verify seat discovery recovery in repeated TLS swaps** — Attribute the failure by RPC on the HTTP drain fixture, then rerun the registered HTTPS repeat series once the drain failure is fixed. ([Record](../server/develop-server-swap-stage-one.md#tls-seat-discovery-repeat))
- **Replace a development Server under active PostgreSQL work** — Repeat the same SCRAM workload with bounded pre-dispatch recovery and a tested compatible fallback. Require zero failed commands, duplicate or missing effects, and manual recovery. ([Record](../server/develop-server-swap.md))
- **Diagnose reader expiry after slow SQL** — If expiry recurs, correlate renewal stage and recorded termination with same-workload write counts and host observations before comparing builds. ([Record](../server/ledger-reader-expiry-incident.md#preregistration))
- **Six-second idle SQLite subscription cross-check** — Repeat the six-second empty-ledger comparison on Linux with one or ten live subscriptions, idle timed CPUs, and one-minute load below the logical CPU count. Investigate an increase of at least 1 CPU ms/s at ten subscriptions if it exceeds the largest A/A pair difference. Also investigate more than three extra recovery statements per subscription per second or growth beyond the subscription count. ([Record](../server/idle-delivery-recovery-cost.md#trial-sqlite-cross-check))
- **Primary Linux idle Delivery recovery cost cohorts** — Use one or ten live subscriptions, empty disposable ledgers, and a six-second idle window with the registered low-load gate. Investigate at least +1 CPU ms/s at ten subscriptions above the A/A spread, over +3 statements per subscription per second, or growth beyond the subscription count. ([Record](../server/idle-delivery-recovery-cost.md#trial-linux-idle-cost))
- **Paired lost-reply recovery with SQLite on macOS** — Repeat the fixed-body, fixed-ID recovery scenario under the primary low-load conditions. Investigate a median increase of at least 100 ms after availability above the A/A spread, and stop timing comparison for any identity, duplication, or CLI outcome mismatch. ([Record](../server/report-recovery-deadline.md#trial-sqlite-lost-reply))
- **Primary Linux lost-Report reply recovery cohorts** — Repeat the lost-reply fixture with the same input and entry point, one fixture at a time, under the registered Linux low-load conditions. Investigate a paired median increase of at least 100 ms after the Server and Worker are available if it exceeds the largest A/A pair difference. Resolve mismatched Report identities, duplicate Reports, or different CLI outcomes before comparing timings. ([Record](../server/report-recovery-deadline.md#trial-linux-report-recovery))
- **Diagnose the hosted SQLite additive-startup watchdog** — If the hosted failure recurs, retain pool acquisition, lock wait, and cleanup timings from the same additive fixture with its existing 1,500 ms deadline and 3,000 ms watchdog. ([Record](../server/sqlite-startup-deadline-under-contention.md#trial-hosted-sqlite-watchdog))
