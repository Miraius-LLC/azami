+++
[[trials]]
date = "2027-01-01"
topic = "storage"
trial_kind = "latency"
title = "Seven history passes in the Team status projection"
status = "Declined"
reason = "At 30,000 Events the seven in-memory passes took 2.1 ms on SQLite and 2.8 ms on PostgreSQL, below the 5 ms criterion."
revisit_when = "A Team in daily use passes 50,000 Events, or the projection alone reaches a 5 ms median in the same status read."
anchor = "team-status-projection"

[[trials]]
date = "2027-01-01"
topic = "storage"
trial_kind = "latency"
title = "Event scan and peer histories behind the shared-window Task order"
status = "On hold"
reason = "With two other Teams in the window, the lookup held the writer for 7.5 ms on SQLite and 9.1 ms on PostgreSQL because it scanned every Event of each Team."
revisit_when = "Prototype one lookup per Event type with a narrow index, and compare writer hold, append cost, and order results on both databases."
anchor = "shared-window-task-order"

[[trials]]
date = "2027-01-01"
topic = "storage"
trial_kind = "latency"
title = "File syncs while saving a Claude window pin"
status = "Declined"
reason = "The sync costs 12 to 23 ms only when a window changes. Removing the directory sync would save about 7 ms and weaken what a power failure leaves behind."
revisit_when = "Window pins change during ordinary delivery, or a save blocks a person or an agent for 50 ms or more with one changed window."
anchor = "window-pin-save"

[[trials]]
date = "2027-01-01"
topic = "storage"
trial_kind = "latency"
title = "Full directory scan for a Claude transcript"
status = "Declined"
reason = "The full scan of 500 project directories took 1.1 ms, below the 5 ms criterion, and it refuses ambiguous transcripts."
revisit_when = "The 512-directory limit changes, or the same lookup reaches a 5 ms median."
anchor = "transcript-lookup"

[[trials]]
date = "2027-01-01"
topic = "storage"
trial_kind = "latency"
title = "Run copies for stale first input candidates"
status = "On hold"
reason = "Two stale Tasks added 2.3 ms on SQLite and 3.3 ms on PostgreSQL to the writer transaction at 30,000 Events."
revisit_when = "Prototype one borrowed history per Team within a claim and compare the same stale and valid candidates."
anchor = "first-input-candidates"

[[trials]]
date = "2027-01-01"
topic = "storage"
trial_kind = "latency"
title = "Ledger-wide waiting scan and open recovery summaries"
status = "Declined"
reason = "At 100 waiting Messages the list took 1.0 ms on SQLite and 3.6 ms on PostgreSQL, and 50 open recoveries took 0.3 ms."
revisit_when = "About 300 Messages wait in one Ledger, or either read reaches a 5 ms median with the same entry point."
anchor = "undelivered-messages-and-recoveries"

[[trials]]
date = "2027-01-01"
topic = "storage"
trial_kind = "latency"
title = "Window index rebuilt for each listed Message"
status = "Declined"
reason = "One table and 20 rebuilt indexes took 0.065 ms for 30 windows and 0.47 ms for 300."
revisit_when = "The list returns more than 20 rows, or the same lookup reaches a 5 ms median."
anchor = "one-window-lookup"

[[trials]]
date = "2027-01-01"
topic = "storage"
trial_kind = "latency"
title = "Process listing for one Antigravity window"
status = "On hold"
reason = "Each lookup took 17 to 18 ms with three windows because it listed every process to find shared daemons."
revisit_when = "Prototype a daemon lookup from the receiver's own connection with attached receivers and the one-daemon rule in place."
anchor = "one-window-lookup"

[[trials]]
date = "2027-01-01"
topic = "storage"
trial_kind = "latency"
title = "Separate seat reads for a changed window"
status = "On hold"
reason = "One changed window spent 6.2 ms in separate seat reads on PostgreSQL. SQLite took 0.4 ms."
revisit_when = "Prototype one seat read per later report and compare one, 10, and 30 changed windows on PostgreSQL."
anchor = "changed-window-seat-checks"

[[trials]]
date = "2027-01-01"
topic = "storage"
trial_kind = "latency"
title = "Queries per Team after a window moves"
status = "On hold"
reason = "For three Teams on PostgreSQL the sender queries held the writer for 1.4 ms and the notice queries for 1.02 ms. The second value is within A/A variation of the criterion."
revisit_when = "Prototype one sender query for all moved Teams and compare the same recipients on both databases."
anchor = "moved-window-notices"

[[trials]]
date = "2027-01-01"
topic = "storage"
trial_kind = "latency"
title = "Full history replay while a moved window is rebound"
status = "On hold"
reason = "An unregistered observation: rebinding three Teams of 30,000 Events took 382 ms on SQLite and 190 ms on PostgreSQL and read 90,000 Event rows in the writer."
revisit_when = "Register a trial that reuses the committed history for the rebind and compare writer hold, recipients, and recorded Events."
anchor = "rebind-history-replay"
+++

# Repeated work at everyday scale

## Preregistration

Registered on 2027-01-01 before any sample of this trial was taken.

- **Question.** Nine code paths repeat a read, scan, lookup, or file sync.
  Does any of them cost enough at everyday size to justify a change?
  This trial measures the baseline only. It changes no product code.
- **Criteria.** A path becomes a candidate for a fix when, at the everyday
  point, its repeated work makes a person or an agent wait 5 ms or more, or
  holds the Ledger writer for 1 ms or more. Compare the median. A path that
  passes on either database is a candidate. Every other path is declined
  with its counts. The tenfold point shows growth and sets the revisit
  condition. It does not select a candidate. The thresholds stay fixed
  after this registration.
- **Attribution.** Count operations first. Time the whole operation that
  contains the repeated work as an upper bound. When that bound crosses a
  threshold, time the repeated part alone and decide on that value.
- **Behavior to keep.** Any proposal must keep the full directory scan that
  refuses two transcripts with the same name, the order of Tasks that share
  a window, the saved window pin before its observation is published, and
  the isolation of an unreadable Team. No proposal may weaken them.
- **Stop.** Stop a path when its fixture cannot reach the repeated work
  through the product function, and report it as unmeasurable.

| Path | Target | Everyday point | Tenfold point | Counts | Threshold |
| --- | --- | --- | --- | --- | --- |
| Team status projection | `project_status`, [run_reads.rs:419](../../../packages/application/src/run_reads.rs#L419) | 30,000 Events, 25 seats | 300,000 Events | History passes | 5 ms wait |
| Shared-window Task order | `window_has_earlier_delivery`, [recovery.rs:177](../../../packages/storage/src/ledger/recovery.rs#L177) | 2 other Teams with a past deferral, 30,000 Events each | 20 other Teams, 30,000 Events each | Statements, peer histories | 1 ms writer |
| Window pin save | `WindowPins::save`, [window_pins.rs:124](../../../apps/worker/src/claude/window_pins.rs#L124) | 1 changed window | 10 changed windows | File syncs | 5 ms wait |
| Transcript lookup | `claude_transcript`, [mod.rs:837](../../../apps/worker/src/claude/qualified/mod.rs#L837) | 500 project directories | 5,000 project directories | Metadata checks | 5 ms wait |
| First input candidates | `claim_first_input`, [first_input.rs:269](../../../packages/storage/src/ledger/messages/direct/first_input.rs#L269) | 2 stale Tasks before 1 valid Task, 30,000 Events | 20 stale Tasks, 300,000 Events | Run copies, statements | 1 ms writer |
| Undelivered Messages and open recoveries | `sent_messages`, [sent.rs](../../../packages/storage/src/ledger/messages/sent.rs), and `delivery_recovery_summaries`, [recovery.rs:521](../../../domain/formation/src/run/recovery.rs#L521) | 100 waiting Messages in the Ledger, 20 from the sender; 50 open recoveries in 30,000 Events | 1,000 waiting, 200 from the sender; 500 open recoveries in 300,000 Events | Rows and Deliveries scanned | 5 ms wait |
| One-window lookup | `unobserved_reason`, [team_messages.rs:337](../../../apps/server/src/workers/team_messages.rs#L337), and `receivers`, [antigravity.rs:546](../../../apps/worker/src/foreground/antigravity.rs#L546) | 30 windows, 20 rows; 3 agy windows | 300 windows, 20 rows; 30 agy windows | Window tables, status files, processes | 5 ms wait |
| Changed-window seat checks | `report_observations`, [workers.rs:1506](../../../apps/server/src/workers.rs#L1506) | 1 changed window of 30, 25 seats | 10 changed windows | Read transactions | 5 ms wait |
| Moved-window notices | `rebind_observed_window`, [rebind.rs:418](../../../packages/storage/src/ledger/rebind.rs#L418), and `address_pending_window_notices`, [window_notices.rs:285](../../../packages/storage/src/ledger/messages/direct/window_notices.rs#L285) | 3 Teams in one window | 30 Teams in one window | Statements per Team | 1 ms writer |

- **Revision and build.** Product baseline
  `24419bcdd3`. Build test executables with the Cargo release profile and
  temporary probes. The probes add fixtures and timers only.
- **Databases.** A file SQLite Ledger and a disposable PostgreSQL 19 in a
  local VM. Paths without SQL run once, without a database.
- **Fixture.** A Team history repeats one recorded Task cycle
  (assignment, Delivery registration, offer, Receipts, Progress and Result)
  for 60% of its Events and uses recorded Messages for the rest. The mix is
  synthetic. Histories are warm unless a row says otherwise.
- **Sampling.** 3 warm-ups, then 30 samples at the everyday point and 10 at
  the tenfold point. Odd and even samples form the two A/A halves. Report
  the median and range. Keep failed and stopped attempts.
- **Machine.** A shared arm64 macOS workstation. Other work can run at the
  same time, so counts are the main evidence and times support them.

## Conditions

- **Revisions.** The baseline is `24419bcdd`. The registration wrote it as
  `24419bcdd3`. There is no candidate revision, because this trial changes
  no product code. Apply the [probe patch](fixtures/repeated-work-at-everyday-scale/probe.patch)
  to the baseline to repeat it.
- **Machine.** Apple M1 Max, 10 cores, 64 GB, macOS 27.3, Rust 1.101.0,
  release profile. Other builds ran on the machine. The one-minute load
  average was between 12 and 46. CPU use was not restricted.
- **PostgreSQL.** PostgreSQL 19.0 in a container on a local VM with 4 CPUs
  and 6 GB. One statement took 0.48 ms and one writer transaction with one
  statement took 2.57 ms at the median, so PostgreSQL times here depend
  strongly on this link. SQLite took 0.006 ms and 0.060 ms.
- **Fixture changes after registration.** Each Task cycle has nine Events.
  The registration did not fix Team sizes for the moved-window path. The
  everyday point used 3 Teams of 30,000 Events and the tenfold point 30
  Teams of 1,000 Events. Whole rebinds used 10 and 5 samples instead of
  30 and 10.
- **Additions after registration.** The sync parts, the scan of one peer,
  the index arms, the 30-window points, and the rebind total were added
  while measuring. They explain a result or describe a proposal. They did
  not move a threshold or an input size.

Run the SQLite probe with the command below. Set `PROBE_PATHS` to `status`,
`first`, `order`, `sent`, `windows`, `changed`, `moved`, or `trip`. The
PostgreSQL test is `postgres_everyday_probe` and needs the
[disposable service](../../development.md#continuous-integration). The Worker
probes are the `everyday_probe` tests of `azami-worker`.

```sh
PROBE_PATHS=status cargo test --release --locked -p azami-server --lib \
  sqlite_everyday_probe -- --nocapture
```

## Results

Times are median milliseconds with the range in parentheses. The everyday
point has 30 samples and the tenfold point 10 unless a row says otherwise.
Counts come from one separate call. All nine paths still repeat the work at
the baseline.

| Path | Repeated work | Everyday | Tenfold | Outcome |
| --- | --- | --- | --- | --- |
| Team status projection | 7 passes over the history in memory | SQLite 2.06 (1.75–2.56), PostgreSQL 2.80 (2.11–3.77) | 188 (163–239), 161 (155–164) | Declined |
| Shared-window order, no deferral | 1 statement that scans each peer's Events | SQLite 7.52 (7.15–8.64), PostgreSQL 9.10 (8.76–10.00) | 76.3 (74.7–80.7), 129.7 (126.1–130.5) | Candidate |
| Shared-window order, past deferral | The same statement and 1 history per peer | SQLite 1.45 (1.20–2.05), PostgreSQL 5.05 (4.43–6.16) | 284 (282–308), 1,665 (1,515–1,721) | Candidate |
| Window pin save | 2 file syncs per changed window | 11.70 (10.3–15.4), then 22.74 (13.8–27.4) | 128, then 156 (124–252) | Candidate |
| Transcript lookup | 1 metadata check per directory, at most 512 | 1.12 (1.00–1.70) | 1.05 (1.03–1.64) | Declined |
| First input candidates, added by stale Tasks | 1 statement and 1 `Run` copy per stale Task | SQLite 2.30, PostgreSQL 3.31 | 247.9, 272.5 | Candidate |
| Undelivered Messages | All waiting Messages in the Ledger | SQLite 1.00 (0.85–1.18), PostgreSQL 3.56 (2.96–4.94) | 2.35, 13.52 (13.03–15.19) | Declined |
| Open recovery summaries | All Deliveries of the Team | SQLite 0.33, PostgreSQL run 0.35 | 107.6, 109.3 | Declined |
| Window index per row | 20 indexes of all windows | 0.065 (0.059–0.102) | 0.471 (0.451–0.539) | Declined |
| Antigravity window lookup | About 1,450 processes listed | 17.91 (16.3–21.6), then 17.20 (15.8–18.9) | 22.38, then 20.03 (19.2–21.1) | Candidate |
| Changed-window seat reads | 3 read transactions per window | SQLite 0.38 (0.26–0.51), PostgreSQL 6.16 (4.85–8.57) | 3.03 (2.70–3.43), 58.1 (48.3–64.8) | Candidate on PostgreSQL |
| Moved-window sender queries | 1 statement per Team | SQLite 0.085 (0.074–0.189), PostgreSQL 1.40 (1.00–2.00) | 0.75, 13.84 (12.8–14.7) | Candidate on PostgreSQL |
| Pending notice queries | 1 statement per Team | SQLite 0.081 (0.065–0.131), PostgreSQL 1.02 (0.73–1.27) | 0.47, 14.14 (11.8–18.0) | Borderline on PostgreSQL |

<a id="team-status-projection"></a>

### Team status projection

The whole read took 2.36 ms on SQLite and 5.96 ms on PostgreSQL. The
PostgreSQL bound crossed 5 ms, so the decision uses the projection alone,
as registered. The remainder is the read transaction. A warm read used
2 and 3 statements and returned 1 row. Growth is faster than the number of
Events: ten times the Events took 57 to 91 times as long.

<a id="shared-window-task-order"></a>

### Shared-window Task order

`task create` calls this lookup while it holds the writer. Two costs appear.

1. To learn whether a peer ever deferred a Delivery, the statement reads
   that peer's Events until it finds one. A peer without a deferral makes
   it read them all. This is the more expensive everyday case.
2. A peer with a deferral has its history checked and its Deliveries
   scanned. One scan took 0.56 ms on SQLite and 0.71 ms on PostgreSQL, so two
   peers account for about 1.1 and 1.4 ms. That sum is derived.

At 20 peers the histories no longer fit the 512 MiB cache together. Each
call read 60,048 rows again, which explains the large tenfold values.

Two index arms ran on the state without a deferral. An index on
`(run_id, event_type)` alone gave 3.45 ms on SQLite and 9.50 ms on
PostgreSQL. One equality lookup per Event type with that index and fresh
statistics gave 0.093 and 0.72 ms. The second arm changed the statement and
the statistics together, so it does not separate them. The cost the index
adds to every append was not measured.

<a id="window-pin-save"></a>

### Window pin save

The file sync took 4.99 ms (4.10–10.72) and the directory sync 6.86 ms
(5.22–16.68). An unchanged window took 0.10 ms and syncs nothing. With 30
changed windows the save took 428 ms and 448 ms in the two runs (5 samples
each). On macOS, Rust's `sync_all` requests a full flush of the drive. Linux was
not measured.

<a id="transcript-lookup"></a>

### Transcript lookup

The time stays flat above 512 directories because the scan stops there.
At 5,000 directories the transcript in the last one was not found. The
limit also means that two transcripts with the same name can go unnoticed
beyond it. This is a correctness question outside this trial's criteria.

<a id="first-input-candidates"></a>

### First input candidates

The whole claim took 2.88 ms without and 5.18 ms with two stale Tasks on
SQLite, and 6.33 ms and 9.64 ms on PostgreSQL. The table gives the
differences of the medians. With 300,000 Events and 20 stale Tasks the
claims took 274 ms and 302 ms. Copying a `Run` took 0.79 ms at 30,000
Events and 21.8 ms at 300,000. Canceling a Task for a seat that has no
conversation yet leaves such a candidate behind.

<a id="undelivered-messages-and-recoveries"></a>

### Undelivered Messages and recoveries

The list used 4 statements on SQLite and 5 on PostgreSQL and returned 23 rows at
both sizes. Between the two PostgreSQL points, linear interpolation reaches
5 ms at about 230 waiting Messages. This is an estimate.

<a id="one-window-lookup"></a>

### One-window lookup

Listing the daemons took 16.8 ms of the 17.2 ms lookup in the second run.
The number of Antigravity windows barely matters. The synthetic processes
had no terminal and no daemon connection. The cost of the foreground and
connection checks is therefore **not measured**, and a real lookup can cost
more.

<a id="changed-window-seat-checks"></a>

### Changed-window seat checks

One changed window used 3 to 4 read transactions. The whole report took
8.09 ms on PostgreSQL. Thirty changed windows took 184.6 ms on PostgreSQL and
8.2 ms on SQLite. In the everyday case there is one window, so a batch
across windows alone saves nothing. The reads for that window must merge.

<a id="moved-window-notices"></a>

### Moved-window notices

The pending notice queries sit at the criterion: the A/A halves gave 0.95
and 1.06 ms. They qualify under the registered rule, with little margin.
The whole notice pass took 29.1 ms on PostgreSQL for three Teams.
It includes reads before the writer and the notices it writes.

<a id="rebind-history-replay"></a>

### Full history replay during a rebind

This path was not one of the nine. The
[rebind](../../../packages/storage/src/ledger/rebind.rs#L347) reads and replays
every Event of each moved Team while it holds the writer.

| Input | SQLite | PostgreSQL | Rows |
| --- | --- | --- | --- |
| 3 Teams, 30,000 Events each, n=10 | 381.8 (370.3–428.3) | 190.1 (178.3–201.3) | about 90,070 |
| 30 Teams, 1,000 Events each, n=5 | 161.8 (149.4–169.4) | 404.3 (397.8–414.9) | about 30,510 |

It costs more than any of the nine paths at the everyday point.

### Earlier attempts and unmeasured values

- The first order, status, first-input, and moved-window runs used a history
  that broke the Formation's own rules, and it was refused as unreadable.
  The 259 ms and 2,558 ms order values from it are invalid. They remain in
  the samples under `sqlite-order-unwarmed`.
- The first window run failed before sampling because the fixture Worker had
  not announced direct delivery. One first-input run stopped because the
  fixture kept a reservation from the previous sample.
- The first SQLite moved-window run was overwritten by its repeat. It gave
  364.6 ms for the whole rebind and 0.085 ms for the sender queries.
- An intermediate SQLite order run was overwritten too. It agreed with the
  reported run: 1.68 ms with and 7.86 ms without a deferral.
- Not measured: Linux and Windows file syncs, attached Antigravity
  receivers, a remote PostgreSQL service, the append cost of an index, and
  every proposal below except the two index arms.

### Originals

The [samples](fixtures/repeated-work-at-everyday-scale/samples.tsv) hold
every retained sample and count. Rows starting with `decision:` support the
table. The first Worker run is `earlier:worker-first-run-busy-host`.

| Original | SHA-256 |
| --- | --- |
| [samples.tsv](fixtures/repeated-work-at-everyday-scale/samples.tsv) | `7f515199ce9d742f50016820d514cf8cc3e3e41d895a40ee31d89fe94672e659` |
| [probe.patch](fixtures/repeated-work-at-everyday-scale/probe.patch) | `d8514833d3de5cc0cdadbc6f93003b2b47aa64734640752d88afb9a822b1ee8e` |
| Registered text, kept by the maintainers | `21a42b85407b0714f159b424d6b4b6c6fd13b502862da5dcb10a0819bad0dc83` |
| Server test executable, not retained | `635a5425bf60430cc5b57fab8142ee3c0eb7ad22e2f3c0e1ec4d49e968c95e0d` |
| Worker test executable, not retained | `6f43911c5e13db8575bd4389b65e1958c486ae8f2f7cdaf2cf54bed9585d69fb` |

## Decision

The registered thresholds decide each path. The Team status projection, the
transcript lookup, the undelivered list with the recovery summaries, and the
Server half of the window lookup are declined. They stay as they are.

The other paths are candidates and remain On hold until a prototype is
measured. No product code changed.

| Candidate | Smallest proposal | Must stay the same |
| --- | --- | --- |
| Shared-window order | Ask for each Event type with its own equality lookup, backed by an index limited to those types. Leave the history scan alone. | The same peers are found, earlier Tasks go first, and an unreadable Team is skipped alone. |
| Window pin save | Drop the directory sync and keep the file sync and the rename. | The pin is saved before its observation is published, a mismatched pin is refused, and a Worker restart finds the pin. |
| First input candidates | Within one claim, load each Team's history once and borrow its `Run` instead of copying it. | Candidate order, skipped closed Tasks, and one reservation per claim. |
| Antigravity lookup | Find the daemon from the receiver's own connection instead of listing every process. | Exactly one attached daemon, the process identity checks before and after, and the refusal of duplicate windows and conversations. |
| Changed-window seat reads | Use the single seat read of the first report for later reports too, and skip windows that need no work. | Each window completes before it is rebound, and the writer checks the seat again. |
| Moved-window queries | Read the senders for all moved Teams in one statement. Do the same for pending notices only if that trial shows a gain. | The same recipients in the same transaction, and an unreadable Team is skipped alone. |

Without a directory sync, a power failure can lose the rename. The process
that owned the pin has ended by then, so the pin would be discarded anyway.
This follows from reading the code and needs a test. Dropping the file sync as
well could leave an unreadable pin that blocks a later save for the same
terminal, so it is not proposed. The file sync that stays took about 5 ms
here, so this step removes a little more than half of the wait.

The measured index covered every Event type. The narrower index in the
proposal is untested.

The file counts, statements, rows, and passes do not depend on the machine.
The times do. The two PostgreSQL-only candidates depend on the round trip
to the database, and the pin save depends on the drive and the platform.

The coordinator, who took no part in the implementation or the measurement,
checked the method behind the declined rows. They recalculated the medians
from the samples, read what the probes time, and matched the checksums. All
agreed. Load from other work makes the times longer, so it does not weaken
a decision to decline.

### Decisions after review

Recorded on 2027-01-01, after the trial.

- **Window pin save: declined.** It runs only when a window changes. Saving
  about 7 ms there does not justify changing what survives a power failure.
- **Changed-window seat reads and moved-window queries: on hold.** Both pass
  the threshold only through the round trip to PostgreSQL. With the database
  on the same machine they are expected to stay below it. This is a
  hypothesis and was not measured.
- **Antigravity lookup: on hold.** Related work on the same code lands first.
- **Shared-window order, first input candidates, and rebind replay.** They
  continue in [Repeated history work in the writer](repeated-history-work-in-writer.md).

## Revisit conditions

- **Declined paths.** Repeat the same probe when the input passes the size
  named in the front matter: 50,000 Events in one Team, about 300 waiting
  Messages in one Ledger, more than 20 listed rows, or a different directory
  limit. Apply the same 5 ms median.
- **Transcript directory limit.** The three machines checked hold 13 to 23
  project directories. Report a skipped directory, or remove the limit, before
  anyone approaches 512, because the lookup misses the rest silently.
- **Candidates.** Register a separate A/B trial for each proposal with the
  same fixture, both databases where SQL is involved, and a test for every
  behavior in the last column. Reject a proposal that changes one of them.
- **Rebind replay.** Register it as its own trial first, because it was
  observed outside this plan.
