# Storage experiments

Experiments for the storage adapter in `packages/storage`.

[Experiment guide](../README.md) · [Improvements index](../improvements/README.md)

## Records

- [CLI round trips to remote PostgreSQL](postgres-cli-round-trips.md)
- [Enrolled Team creation occupancy reads](enrolled-create-occupancy-reads.md)

- [SQLite ledger reads during replay](ledger-replay-read.md)
- [Member credential writer hold on full replay](member-credential-writer-fallback.md)
- [Member credential writer hold time](member-credential-writer-hold.md)
- [SQLite ledger append and replay baseline](sqlite-ledger-baseline.md)

## Raw samples

- [samples.csv](fixtures/ledger-replay/samples.csv)

<!-- Generated topic decisions -->

## Adopted

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-23 | Diagnosis | Separate Ledger reader renewal writer and commit time | Adopted | Unchanged SQLite renewals omit one activation statement. Four-reader median hold fell from 0.989 to 0.426 ms in the confirmation, with one sync per renewal on both revisions. | [Record](../storage/ledger-reader-renewal-writer.md) |
| 2026-12-21 | Latency | Share committed Ledger Events across reads and writes | Adopted | Sharing committed chunks eliminated 37,700 writer-held Event copies while preserving the wait snapshot and the one-row history query. | [Record](../storage/committed-history-reads.md#shared-reader-writer-follow-up) |
| 2026-12-21 | Diagnosis | Reuse committed history for routine Member reads | Adopted | Five warmed commands decoded zero unchanged Events. With one Event appended per command, each decoded one Event. | [Record](../storage/committed-history-reads.md#routine-member-read-follow-up) |
| 2026-12-21 | Latency | Measure history reads for Member listing | Adopted | The enrolled Member list stopped rereading complete warm histories on both backends, with equivalent responses. | [Record](../storage/member-list-history-reads.md#results) |
| 2026-12-21 | Diagnosis | Count complete history reads at seated command entry | Adopted | A retained Team now serves Member show and waited Reports without a full history read, with the same authority checks. | [Record](../storage/member-show-and-entry-history-reads.md) |
| 2026-12-21 | Diagnosis | Exclude unavailable Reports from coordinator handovers | Adopted | The same fixture returned one deliverable Report instead of three waiting rows on both backends, and left the two unavailable rows untouched. | [Record](../storage/report-retarget-rows.md) |
| 2026-12-21 | Diagnosis | Bound compact Receipt lookups in sent Message lists | Adopted | Shared indexed ranges reduced dense lookup repetitions from 2,000 to one while preserving the exact unresolved total. | [Record](../storage/sent-message-receipt-lookup.md) |
| 2026-12-21 | Diagnosis | Diagnose the direct delivery waiting query on reconnect | Adopted | Adopted the Team-start CASE guard after it removed the per-Message scans and preserved ordered results on the isolated PostgreSQL 19 fixture. | [Record](../storage/waiting-delivery-sql.md) |
| 2026-12-21 | Latency | Reuse committed history for Worker deferrals | Adopted | The warm deferral decoded zero of 40,000 prior Events and retained eight PostgreSQL exchanges. Every paired latency gain exceeded the largest A/A difference. | [Record](../storage/worker-delivery-history-reuse.md#worker-deferrals) |
| 2026-12-21 | Latency | Reuse committed history when a Worker reconnects | Adopted | The warm reconnect scan decoded three new Events instead of 80,004 and reduced PostgreSQL exchanges from 13 to five for the same ordered candidates. | [Record](../storage/worker-delivery-history-reuse.md#worker-reconnect) |
| 2026-12-21 | Memory | Reuse writer history under mixed Formation writes | Adopted | All six storage regressions passed. The candidate retained 70–85 MiB less anonymous memory in two matched isolated mixed-write runs. | [Record](../storage/writer-history-reuse.md) |
| 2026-12-20 | Diagnosis | Verify active Team directory reads on the retained Ledger | Adopted | SQLite and PostgreSQL both return 95,793 Event rows instead of 136,399, with the same active placements and visible Team IDs. | [Record](../storage/active-team-directory-retained-ledger.md#results) |
| 2026-12-20 | Wall | Skip ended Teams and share replay in the active directory | Adopted | Both backends reduced prepared directory Event reads from 136,399 to 95,793 with unchanged fixture output. | [Record](../storage/active-team-directory.md#results) |
| 2026-12-20 | CPU | Reuse committed Team history in wait and directory reads | Adopted | Held waits and Team directory Execute decoded fewer Events and used less CPU while preserving the existing wait SQL budget. | [Record](../storage/committed-history-reads.md) |
| 2026-12-20 | Diagnosis | Use current seats for Message routing | Adopted | On the retained SQLite Ledger fixture, Message preparation reads two exact Events for a Member address and four for a Team name instead of replaying 20,000 Events. Task Result writes and valid Delivery reservations still replay the relevant Team. | [Record](../storage/current-seat-writer-reads.md) |
| 2026-12-20 | Wall | Replay 4 instead of 70,000 Event rows during seat discovery | Adopted | Both backends returned 4 instead of 70,000 Events and preserved the same two seats in both generations. | [Record](../storage/discovery-candidate-histories.md) |
| 2026-12-20 | Diagnosis | Count Team replays while Message notices remain pending | Adopted | On both backends, one cold replay served 60 idle notice scans or two idle sweeps with the same pending result. | [Record](../storage/idle-message-notice-replays.md) |
| 2026-12-20 | Diagnosis | Resume writer history from committed Team Events | Adopted | In the 40,000-Event fixture, the warm writer reads only the committed suffix on the measured commands. Member addition falls from 80,014 Event rows to one and Delivery input admission falls from 40,012 rows to one. | [Record](../storage/incremental-writer-history.md) |
| 2026-12-20 | Latency | Separate Message expiry from notice history replay | Adopted | Expiry committed before blocked history replay, and a competing writer entered in both candidate runs. | [Record](../storage/message-sweep-writer.md#results) |
| 2026-12-20 | Wall | Reuse one Team replay within a Member write transaction | Adopted | Both backends replayed one 20,000-Event history for each of the five prepared write cases. | [Record](../storage/one-replay-per-member-write.md) |
| 2026-12-20 | Diagnosis | Count Event rows in the scoped single-table control | Adopted | Both backends returned 5,000 instead of 20,000 rows for the scoped operations. | [Record](../storage/scoped-single-table-control.md) |
| 2026-12-16 | Diagnosis | Qualify coordinator announcement resource budgets | Adopted | Batched collision checks kept maximum-audience sends and lookups within the preregistered targets in the measured PostgreSQL fixture. | [Record](../storage/coordinator-announcement-budget.md) |
| 2026-12-16 | Latency | Remove the writer fence from Message reads | Adopted | All 48 contended reads finished before writer completion, up from zero. Access and body retention checks still pass. | [Record](../storage/message-read-snapshot.md#results) |
| 2026-12-16 | Diagnosis | Restore each Team once per Message notice scan | Adopted | Three notices across two Teams need two history reads instead of three. Notice order and attempts matched. | [Record](../storage/message-read-snapshot.md#results) |
| 2026-12-16 | Latency | Measure shared Formation entry for Message commands | Adopted | All three reads used one connection and two RPCs instead of three and six. Only the lookup timing improvement cleared the baseline A/A spread. | [Record](../storage/message-shared-entry.md#results) |
| 2026-12-16 | Latency | Measure shared Formation entry for new Message sends | Adopted | Healthy sends used one connection and two RPCs instead of four and seven. Local timing was within the baseline A/A spread. | [Record](../storage/message-shared-entry.md#send-comparison-results) |
| 2026-12-16 | Latency | Measure full Team history and reuse the Execute read snapshot | Adopted | Three Team-scoped reads each save one full history and four SQL exchanges. Both candidate cohorts had lower medians with unchanged request and lock counts. | [Record](../storage/one-snapshot-execute-read.md#results) |
| 2026-12-16 | Diagnosis | Verify PostgreSQL 19 advisory lock counters | Adopted | The cumulative counter recorded the successful long wait but excluded the timed-out contender. Use it with pg_locks and Azami traces during diagnosis. | [Record](../storage/postgresql-19-fit.md#lock-observation) |
| 2026-12-16 | Latency | Use read snapshots for Team status, seat discovery and Message lookup | Adopted | Team status 2 to 0, lookup 4 to 2 and send 5 to 4 locks. Mixed send and Progress waits cleared the variance gate. | [Record](../storage/read-snapshots-without-writer.md#results) |
| 2026-12-16 | Latency | Decode stored V2 Report facts without a JSON text round trip | Adopted | With the candidate payload type shared by both arms, omitting the JSON text round trip reduced median codec time on 11,800 synthetic rows from 7.357 to 4.914 ms. Independent compatibility tests preserved decoded results and error classes. | [Record](../storage/report-history-decode-once.md) |
| 2026-12-16 | CPU | Reuse one Team restoration per delivery candidate page | Adopted | Fixture database ingress fell from 141–251 to 9–11 MiB/s. Deployed Server ingress fell from 95.8 to 7.5 MiB/s in one before-and-after observation. | [Record](../storage/restore-team-once.md) |
| 2026-12-15 | Diagnosis | Scope enrolled Team creation occupancy reads | Adopted | With 32 closed Teams, both backends return 4 events for replay instead of 104. A PostgreSQL CLI create still uses 44 application SQL exchanges. | [Record](../storage/enrolled-create-occupancy-reads.md) |
| 2026-12-15 | Latency | Measure the Ledger startup guard | Adopted | Median added storage startup time was 0.056 ms for SQLite and 1.969 ms for local PostgreSQL, within the registered limits. | [Record](../storage/guard-startup-cost.md) |
| 2026-12-15 | Diagnosis | Count application SQL statements for common CLI commands | Adopted | The measured application SQL counts fell. The integrated CLI test guards both databases with one and 32 Teams. | [Record](../storage/postgres-cli-exchange-budget.md) |
| 2026-12-15 | Diagnosis | Count first-sweep SQL exchanges for batched Task wait | Adopted | The first sweep uses 15 application SQL exchanges for all four candidate cases. The eight-Task before counts were 43 for empty pages and 48 for a Result on the last visit. | [Record](../storage/task-wait-batch-counts.md) |
| 2026-12-12 | Latency | Reduce writer occupancy during Member credential revalidation | Adopted | The reduction exceeded the registered 20 ms threshold on both backends. Apply the committed suffix for ordinary Assignment and Report updates. Use full replay for other Events to retain established seating, Run end, and Receipt rules. | [Record](../decisions/member-credential-seat-replay.md#trial-record) |
| 2026-12-07 | Instructions | Decode fixed SQLite ledger columns by position | Adopted | The improvement exceeded the adoption threshold and preserved normalized output. Most of the remaining read cost is in SQLx fetching, at about 17,000 instructions per event. Stop tuning this path in Azami for now. | [Record](../decisions/decode-sqlite-ledger-columns-by-position.md) |

## Declined

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-16 | Latency | Compare PostgreSQL 19 TOAST codecs on ordered Ledger reads | Declined | The bundled LZ4 default cut warm synthetic history execution from 28.745 to 17.547 ms. Keep the upstream default without adding a codec override or rewriting stored Events. | [Record](../storage/postgresql-19-fit.md#ordered-history) |
| 2026-12-07 | Latency | Enable SQLite WAL with full synchronization | Declined | Keep the current journal settings for v0.0.1. The 100-event result falls short of the adoption criterion. Revisit under quieter matched conditions with a fresh A/A baseline, full synchronization, and recovery verification. | [Record](../decisions/sqlite-wal-full.md) |

## On hold

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-21 | Diagnosis | Count chunk visits in a tail-only Team history read | On hold | At 41,798 Events the warm cursor checked 69 cached chunks, partitioned once, and decoded no Events from SQL. | [Record](../storage/committed-history-reads.md#tail-traversal-follow-up) |
| 2026-12-21 | Latency | Measure the Team status window notice read | On hold | Team status added one PostgreSQL statement with a p95 of 0.053–0.063 ms. CLI latency stayed inside A/A variation on both synthetic Teams. | [Record](../storage/team-show-window-notice-cost.md) |
| 2026-12-20 | Diagnosis | Limit cancellation notice discovery to matching Events | On hold | Full-sweep scans dropped from about 65,000 ledger rows to at most 40 matching rows. Integration and migration rehearsal are pending. | [Record](../storage/cancellation-notice-index.md) |
| 2026-12-20 | Diagnosis | Identify long PostgreSQL Ledger writer holders | On hold | Live-notice reconciliation held the writer longest in all four synthetic cohorts. Production holder attribution remains open. | [Record](../storage/ledger-writer-holders.md) |
| 2026-12-20 | Diagnosis | Attribute concurrent Message write deadlines | On hold | The quiet baseline completed 81 sends and isolated writer queue growth. The proposed reduction in Prepare work is untested. | [Record](../storage/message-write-burst.md#concurrent-message-write-deadlines) |
| 2026-12-20 | Diagnosis | Resume the four-peer Message comparison | On hold | The resumed comparison recorded all 96 Messages. A heavier tail appeared across four peer Teams, but the fixture did not reproduce the reported unknown outcome. | [Record](../storage/message-write-burst.md#resumed-four-team-measurement) |
| 2026-12-16 | CPU | Attribute idle PostgreSQL reads and CPU by Server loop | On hold | Completed Delivery registrations drove steady full-Team replays. Page-local restoration was adopted in the separate follow-up. Terminal-history filtering remains open. | [Record](../storage/idle-history-reads.md#results) |
| 2026-12-16 | Latency | Measure Ledger writer contention with eight seated callers | On hold | The separate read snapshot trial adopted removing writer locks from status and discovery. Task append replay and the Message sweep remain open. | [Record](../storage/ledger-lock-contention.md) |
| 2026-12-16 | Latency | Attribute seated command latency across CLI, RPC and PostgreSQL | On hold | Idle history replay was identified and addressed first. Deployment TCP timings weaken the case for large network RTT as the cause of the observed latency. | [Record](../storage/live-read-latency.md#results) |
| 2026-12-15 | Latency | Attribute CLI latency to remote PostgreSQL exchanges | On hold | Static counts and a measurement plan exist. The isolated remote TLS fixture and instrumented builds are pending. | [Record](../storage/postgres-cli-round-trips.md) |
| 2026-12-15 | Latency | Attribute PostgreSQL command latency and test a warm pool | On hold | The isolated harness passed its short rehearsal. Formal paired latency samples are pending. | [Record](../storage/postgres-command-latency.md) |
| 2026-12-15 | Diagnosis | Count SQL operations before and after shared Formation command entry | On hold | The candidate passed the counted one-Team and ten-Team fixtures with fewer exchanges. The fixed process matrices and ledger rollback passed. Simultaneous mixed Servers and backup recovery remain unchecked. | [Record](../storage/shared-command-entry-counts.md) |
| 2026-12-15 | Diagnosis | Count private Team Message storage exchanges | On hold | Writer-fenced Message entry reduced cross-Node CLI write from 77 to 63 SQL exchanges, exact read from 41 to 33, and lookup from 42 to 34. Writer occupancy remains unmeasured. | [Record](../storage/team-message-sql-counts.md) |
| 2026-12-12 | Latency | Primary Member credential fallback timing plan | On hold | Host load exceeded the gate before the timed Linux SQLite and PostgreSQL cohorts could run. | [Record](../storage/member-credential-writer-fallback.md#trial-records) |
| 2026-12-12 | Latency | Auxiliary SQLite Member credential fallback baseline | On hold | One pair per condition preserved outputs and stayed below the 20 ms threshold, with no estimate of timing variation. | [Record](../storage/member-credential-writer-fallback.md#trial-records) |
| 2026-12-11 | Diagnosis | Index the report-body retention query | On hold | The batch already bounds deletions. Before adding a migration and write amplification, measure the query against the current two-second budget and include the cost to ledger writes. Revisit if scans approach the budget or expired content regularly remains after cleanup. | [Record](../decisions/index-report-body-retention.md) |
| 2026-12-07 | Latency | Use SQLite WAL with synchronous=NORMAL | On hold | Revisit after measuring again with one transaction per command. | [Record](../decisions/sqlite-wal-and-normal-synchronous.md) |

## In progress

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-21 | Memory | Shrink Ledger Event slots on a mixed Team history | In progress | Compare variant layout and isolated Linux memory under the observed mix of legacy delivery, Message and Task Events. | [Record](../storage/ledger-event-slot-real-mix.md) |

## Stopped

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-21 | Latency | Member listing with a changing observation timestamp | Stopped | The byte comparison included the receipt time of the refreshed observation. | [Record](../storage/member-list-history-reads.md#stopped-attempts) |
| 2026-12-21 | Latency | Member listing with a short fixture Worker lease | Stopped | The Worker lease expired before the baseline sampling finished. | [Record](../storage/member-list-history-reads.md#stopped-attempts) |
| 2026-12-20 | Wall | Check for ended Teams for every candidate Event | Stopped | The SQLite warm-up stalled on the row-correlated ended-Team lookup. | [Record](../storage/active-team-directory.md#stopped-attempts) |
| 2026-12-20 | Diagnosis | Validate the cancellation index probe | Stopped | Two probes stopped before valid comparison: direct index-name lookup missed the bitmap node and the next probe exposed a mismatch in the counted boundary. | [Record](../storage/cancellation-notice-index.md#stopped-index-probes) |
| 2026-12-20 | Diagnosis | Capture conditions for Message notice replay samples | Stopped | Localized CPU headers interrupted the first queued run before samples. | [Record](../storage/idle-message-notice-replays.md#stopped-environment-capture) |
| 2026-12-20 | Diagnosis | Compare four seated sends to one or four peer Teams | Stopped | The second FIFO slot did not open within 600 seconds of the first acquisition. Both tickets were released before any workload ran. | [Record](../storage/message-write-burst.md#follow-up-on-four-team-sends) |
| 2026-12-16 | CPU | Seed the initial idle Delivery history fixture | Stopped | The domain rejected a standalone seat change without a seating batch header, before measurement. | [Record](../storage/idle-history-reads.md#stopped-fixture) |
| 2026-12-16 | Latency | Open the initial 40 ms database-link fixture | Stopped | The original setup deadline expired during disposable Team creation, before any timed command. | [Record](../storage/live-read-latency.md#stopped-setup) |
| 2026-12-16 | Latency | Run the initial Message snapshot probe | Stopped | The probe expected an initial notice attempt of zero and failed during warm-up. | [Record](../storage/message-read-snapshot.md#initial-probe) |
| 2026-12-16 | Latency | Start the initial Message shared-entry database fixture | Stopped | A client-only PostgreSQL installation and an unrelocated Server bottle both failed before the disposable cluster started. No timed sample ran. | [Record](../storage/message-shared-entry.md#stopped-fixture) |
| 2026-12-16 | Latency | Compare Execute with the initial candidate archive | Stopped | The source copy omitted the product patch. Both arms ran the baseline implementation. | [Record](../storage/one-snapshot-execute-read.md#wrong-source) |
| 2026-12-16 | Latency | Open the first PostgreSQL 19 codec fixture | Stopped | The bundled psql failed to resolve a libpq symbol before any samples were taken. | [Record](../storage/postgresql-19-fit.md#first-attempt) |
| 2026-12-16 | Latency | Trace the first read snapshot candidate | Stopped | The shared transaction lost a completion trace for the retained Progress preparation lock. | [Record](../storage/read-snapshots-without-writer.md#discarded-trace-comparison) |
| 2026-12-15 | Latency | Prepare the direct and delayed PostgreSQL TLS transports | Stopped | Two smoke attempts exited on a shadowed access rule and relay close handling before the corrected smoke. | [Record](../storage/postgres-command-latency.md#transport-smoke) |

## Revisit conditions

- **Count chunk visits in a tail-only Team history read** — If production CPU points to chunk traversal, compare tail cursor work under the same append trace and a representative long-lived cache. ([Record](../storage/committed-history-reads.md#tail-traversal-follow-up))
- **Member listing with a changing observation timestamp** — Compare the same enrolled Prepare and Execute responses after excluding the two volatile observation fields. ([Record](../storage/member-list-history-reads.md#stopped-attempts))
- **Member listing with a short fixture Worker lease** — Repeat the same 12 warm requests per command with a lease longer than the timed cohort. ([Record](../storage/member-list-history-reads.md#stopped-attempts))
- **Measure the Team status window notice read** — Repeat authorized Team status with retained notices and representative database latency if the query or its data distribution changes. ([Record](../storage/team-show-window-notice-cost.md))
- **Check for ended Teams for every candidate Event** — Rerun the 29-Team prepared directory trial only with a plan that checks once per candidate Team. ([Record](../storage/active-team-directory.md#stopped-attempts))
- **Limit cancellation notice discovery to matching Events** — Run the same bound query on a representative Ledger. Before deployment, time the combined index build with writers stopped. ([Record](../storage/cancellation-notice-index.md))
- **Validate the cancellation index probe** — Repeat the same bound query with recursive plan inspection and separate matching and returned row counts. ([Record](../storage/cancellation-notice-index.md#stopped-index-probes))
- **Capture conditions for Message notice replay samples** — Keep environment capture independent of localized CPU headings and repeat the same 60-call replay fixture. ([Record](../storage/idle-message-notice-replays.md#stopped-environment-capture))
- **Identify long PostgreSQL Ledger writer holders** — Use a tagged writer-hold event to identify the live holder. If it is notice reconciliation, compare Team-bounded sweeps against the same eight-Team PostgreSQL 19 workload and verify notice progress and outcomes. ([Record](../storage/ledger-writer-holders.md))
- **Attribute concurrent Message write deadlines** — Repeat the seated PostgreSQL burst with a larger Team history and require paired reductions in writer hold and 14-send p95 beyond A/A spread, with equivalent authorization and durable outcomes. ([Record](../storage/message-write-burst.md#concurrent-message-write-deadlines))
- **Compare four seated sends to one or four peer Teams** — Acquire both FIFO slots within the registered limit and compare 12 four-send waves per route distribution on PostgreSQL 19, matching CLI outcomes and writer wait to durable Message Events. ([Record](../storage/message-write-burst.md#follow-up-on-four-team-sends))
- **Resume the four-peer Message comparison** — Use retained live Server and PostgreSQL timing to identify the incident phase, or repeat the paired four-send fixture with a documented production-like Team history and the same durable-outcome checks. ([Record](../storage/message-write-burst.md#resumed-four-team-measurement))
- **Attribute idle PostgreSQL reads and CPU by Server loop** — Measure residual restoration after the adopted page reuse before considering terminal-registration filtering. ([Record](../storage/idle-history-reads.md#results))
- **Seed the initial idle Delivery history fixture** — Use a validated seating batch with shared command identity before collecting the idle samples. ([Record](../storage/idle-history-reads.md#stopped-fixture))
- **Measure Ledger writer contention with eight seated callers** — Measure residual Task append and Message sweep contention before testing either remaining proposal against the 10,000-Event eight-seat baseline. ([Record](../storage/ledger-lock-contention.md))
- **Attribute seated command latency across CLI, RPC and PostgreSQL** — After page reuse is deployed, measure residual client and Server latency. Reopen round-trip work if correlated Server spans and warm same-driver SQL timings show a material remaining cost. ([Record](../storage/live-read-latency.md#results))
- **Open the initial 40 ms database-link fixture** — Start a fresh database with the expanded setup-only deadline, and retain the original uncertain outcome. ([Record](../storage/live-read-latency.md#stopped-setup))
- **Run the initial Message snapshot probe** — Use the documented initial attempt of one and the same body, order, and pagination assertions. ([Record](../storage/message-read-snapshot.md#initial-probe))
- **Start the initial Message shared-entry database fixture** — Retry with a working relocated PostgreSQL 19 Server and compatible client on the same loopback fixture. ([Record](../storage/message-shared-entry.md#stopped-fixture))
- **Compare Execute with the initial candidate archive** — Verify changed sources in the release archive, then rerun the four cohorts and require one fewer history on each eligible path. ([Record](../storage/one-snapshot-execute-read.md#wrong-source))
- **Compare PostgreSQL 19 TOAST codecs on ordered Ledger reads** — Repeat paired ordered reads with a sanitized production-shaped distribution on both codecs if residual Team history execution exceeds 10 ms after reuse and large Events are common. Use the same 15% regression gate and A/A spread check. ([Record](../storage/postgresql-19-fit.md#ordered-history))
- **Open the first PostgreSQL 19 codec fixture** — Repeat the same fixture with a working psql 19 client and keep the server binary fixed. Require a successful settings query before timing. ([Record](../storage/postgresql-19-fit.md#first-attempt))
- **Trace the first read snapshot candidate** — Use the read and write transaction wrappers to complete the shared placement check, then require both Progress lock samples in every measured run. ([Record](../storage/read-snapshots-without-writer.md#discarded-trace-comparison))
- **Attribute CLI latency to remote PostgreSQL exchanges** — Use the registered one-seat fixture on a disposable server VM and separate TLS PostgreSQL host. Reconcile the exchanges in the baseline, quantify the A/A spread, then test one candidate against the registered latency and correctness criteria. ([Record](../storage/postgres-cli-round-trips.md))
- **Attribute PostgreSQL command latency and test a warm pool** — Reserve two quiet slots (30 and 50 minutes), pin the binaries, and enter slot 2 only if the delayed task create trial passes the registered slot 1 gate. ([Record](../storage/postgres-command-latency.md))
- **Prepare the direct and delayed PostgreSQL TLS transports** — Verify TLS and backend reuse on both routes before starting the CLI budget fixture. ([Record](../storage/postgres-command-latency.md#transport-smoke))
- **Count SQL operations before and after shared Formation command entry** — Complete simultaneous mixed-Server and backup recovery checks. Preregister the off-host TLS comparison when a separate infrastructure team can provide isolated resources. ([Record](../storage/shared-command-entry-counts.md))
- **Count private Team Message storage exchanges** — Measure writer occupancy in a separate controlled trial if the count or operational evidence warrants it. ([Record](../storage/team-message-sql-counts.md))
- **Primary Member credential fallback timing plan** — Apply the registered low-load gate and use identical fixture digests, outcomes and the planned A/A and A/B counts. ([Record](../storage/member-credential-writer-fallback.md#trial-records))
- **Auxiliary SQLite Member credential fallback baseline** — Repeat the primary protocol with the registered load gate and compare paired writer occupancy against its A/A variation and 20 ms threshold. ([Record](../storage/member-credential-writer-fallback.md#trial-records))
- **Index the report-body retention query** — Compare the current join and a retention index on SQLite and PostgreSQL with large live sets and expired backlogs. Revisit if scans approach two seconds or expired content regularly remains after cleanup. Measure the effect on Ledger writes. ([Record](../decisions/index-report-body-retention.md))
- **Use SQLite WAL with synchronous=NORMAL** — Compare SQLite WAL synchronous modes after each command uses one transaction. Apply adoption criteria to write latency, read p99, and the longest observed read wait during concurrent writes. ([Record](../decisions/sqlite-wal-and-normal-synchronous.md))
- **Enable SQLite WAL with full synchronization** — Repeat the SQLite command workload under quieter matched conditions with a fresh A/A baseline and full synchronization. Recheck recovery and retain the registered write threshold. Add read p99 and the longest observed read wait during concurrent writes to the adoption criteria. ([Record](../decisions/sqlite-wal-full.md))
