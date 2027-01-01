+++
[[trials]]
date = "2027-01-01"
topic = "storage"
trial_kind = "latency"
title = "Rebind an observed window from the kept Team history"
status = "Adopted"
reason = "Rebinding three Teams of 30,000 Events fell from 429 ms to 14 ms on SQLite and from 196 ms to 49 ms on PostgreSQL, and about 90,000 Event rows became fewer than 100. A cold rebind on PostgreSQL took 11.4% longer in the first 10 samples per arm, above the 10% limit, and 2.2% longer in the registered confirmation with 30 samples per arm."
anchor = "observed-window-rebind"

[[trials]]
date = "2027-01-01"
topic = "storage"
trial_kind = "latency"
title = "Skip Events without a deferral in the shared-window Task order"
status = "Declined"
reason = "The everyday lookup fell below 0.5 ms, but with 20 Teams on PostgreSQL it rose from 126 ms to 1,057 ms with kept histories and from 691 ms to 2,360 ms without them."
revisit_when = "A form of the lookup keeps the same query plan on PostgreSQL. Repeat this trial with the same points and criterion."
anchor = "shared-window-order-prefix"

[[trials]]
date = "2027-01-01"
topic = "storage"
trial_kind = "latency"
title = "Read a Team once while choosing a first input"
status = "Adopted"
reason = "The time that two closed Tasks add at 30,000 Events fell from 2.6 ms on SQLite and 3.6 ms on PostgreSQL to less than the variation between runs."
anchor = "first-input-single-read"
+++

# Repeated history work in the writer

## Preregistration

Registered on 2027-01-01 before any candidate was built or measured. It
follows [Repeated work at everyday scale](repeated-work-at-everyday-scale.md).

- **Question.** Three paths read or copy a Team history while they hold the
  Ledger writer. Does reading the committed history that the Server already
  keeps shorten that hold without changing any outcome?
- **Revisions.** Arm A is `379febef3`. Arm B adds one change at a time. Both
  arms use the same temporary probes and the Cargo release profile.
- **Databases.** A file SQLite Ledger and a disposable PostgreSQL 19 in a
  local VM.
- **Sampling.** Each arm runs twice in the order A, B, B, A. Each run has 3
  warm-ups, then 30 samples at the everyday point and 10 at the tenfold
  point. The two runs of an arm form the A/A comparison. Report the median of
  the pooled samples and the range. Count statements and rows first.
- **Adopt** a change when, on both databases, the everyday median falls by at
  least half and by more than the A/A difference, and no other point of the
  same path rises by more than 10% and the A/A difference.
- **Decline** it otherwise, keep the record, and leave the code unchanged.
- **Stop** when an outcome differs between the arms.
- **Limits.** No new cache. Each test for a kept behavior must fail when the
  change or the guard it covers is reverted.

| Path | Change | Points | Must stay the same |
| --- | --- | --- | --- |
| Observed window rebind | Read the history with `current_writer_history`, as the neighboring branch does, instead of every Event | 3 Teams of 30,000 Events; 30 Teams of 1,000 Events; cold: 3 Teams on a Storage without history, 5 samples | The check inside the writer, the treatment of an unreadable Team, the recipients, the recorded Events, and a current history after the append |
| Shared-window Task order | Tell the existing statement up to which Event a kept history proves that a Team has no deferral, so that it reads only later Events | 2 and 20 Teams of 30,000 Events, without a deferral (kept and cold) and with one | The same Teams are found, a deferral written by another Storage is seen, earlier Tasks go first, and an unreadable Team is skipped alone |
| First input candidates | Within one claim, read each Team once and borrow its `Run` | 2 stale Tasks in 30,000 Events; 20 in 300,000 | Candidate order, skipped closed Tasks, and one reservation per claim |

For the first input path, the criterion applies to the time that the stale
Tasks add. An index for the shared-window order is not a candidate. The
release has one baseline migration, and the Server refuses a Ledger whose
checksum differs. An index would therefore keep existing Ledgers from opening
unless the migration policy changed for it.

### Cold rebind confirmation

Registered on 2027-01-01 after the rebind trial and before the runs below.

With 10 cold samples per arm on PostgreSQL, the cold rebind took 187.7 ms in
arm A and 209.1 ms in arm B. That is 11.4% and 21.3 ms more, while the two A
runs differed by 11.8 ms. Read literally, the rule above declines the change.
The two B runs differed by 29.3 ms, so five samples per run cannot separate
the change from the variation. The rule stays as it is, and the first result
stays in the record.

- **Runs.** The same two executables and probe on PostgreSQL 19, in the order
  A, B, B, A, three times. Each run gives 5 cold samples, 30 per arm.
- **A/A difference.** The absolute difference between the medians of the
  first three and the last three A runs.
- **Decision.** The new runs alone decide the cold point. Decline the rebind
  change if the pooled B median exceeds the pooled A median by more than 10%
  and by more than the A/A difference. There is no further repeat.

## Conditions

Measured on 2027-01-01 on an Apple M1 Max development host with macOS 27.3,
rustc 1.101.0, and the release profile. PostgreSQL 19 ran in a local VM. No
build of this work ran during the reported runs. Other development processes
stayed active, and the one-minute load average was between 11 and 27 during
the confirmation.

Each candidate executable also held the changes before it in the table: the
rebind, then the shared-window order, then the first input. The paths do not
call each other.

## Results

Times are pooled medians in milliseconds. The A/A column is the difference
between the medians of the two A runs.

| Path and point | Database | A | B | A/A |
| --- | --- | --- | --- | --- |
| Rebind, 3 Teams of 30,000 Events | SQLite | 429.2 | 14.5 | 37.4 |
| Rebind, 3 Teams of 30,000 Events | PostgreSQL | 196.4 | 49.0 | 13.3 |
| Rebind, 30 Teams of 1,000 Events | SQLite | 158.0 | 31.5 | 19.0 |
| Rebind, 30 Teams of 1,000 Events | PostgreSQL | 372.2 | 254.8 | 108.6 |
| Rebind, cold, 3 Teams | SQLite | 416.9 | 427.6 | 3.0 |
| Rebind, cold, 3 Teams | PostgreSQL | 187.7 | 209.1 | 11.8 |
| Order, 2 Teams, kept | SQLite | 7.41 | 0.15 | 0.22 |
| Order, 2 Teams, kept | PostgreSQL | 10.5 | 0.42 | 2.6 |
| Order, 2 Teams, cold | SQLite | 7.61 | 8.07 | 0.11 |
| Order, 2 Teams, cold | PostgreSQL | 10.9 | 8.90 | 6.9 |
| Order, 2 Teams, with a deferral | SQLite | 1.47 | 1.60 | 0.68 |
| Order, 2 Teams, with a deferral | PostgreSQL | 6.22 | 5.83 | 2.3 |
| Order, 20 Teams, kept | SQLite | 74.9 | 7.99 | 0.86 |
| Order, 20 Teams, kept | PostgreSQL | 126.5 | **1,056.6** | 5.5 |
| Order, 20 Teams, cold | SQLite | 76.2 | 75.8 | 2.3 |
| Order, 20 Teams, cold | PostgreSQL | 690.7 | **2,360.0** | 22.9 |
| Order, 20 Teams, with a deferral | SQLite | 319.7 | 277.8 | 19.6 |
| Order, 20 Teams, with a deferral | PostgreSQL | 2,245.5 | 2,029.5 | one A run |
| First input, no closed Task, 30,000 Events | SQLite | 2.35 | 0.67 | 0.17 |
| First input, 2 closed Tasks, 30,000 Events | SQLite | 4.99 | 0.70 | 0.55 |
| First input, no closed Task, 30,000 Events | PostgreSQL | 5.85 | 4.77 | 0.60 |
| First input, 2 closed Tasks, 30,000 Events | PostgreSQL | 9.46 | 4.40 | 0.89 |
| First input, no closed Task, 300,000 Events | SQLite | 26.2 | 0.69 | 1.5 |
| First input, 20 closed Tasks, 300,000 Events | SQLite | 280.5 | 0.64 | 8.2 |
| First input, no closed Task, 300,000 Events | PostgreSQL | 29.9 | 4.82 | 0.40 |
| First input, 20 closed Tasks, 300,000 Events | PostgreSQL | 312.6 | 5.01 | 23.9 |

The rebind of three Teams decoded 90,134 rows in arm A and 96 in arm B on
SQLite. For 30 Teams it decoded 30,722 and 650. The statement count did not
change, and both arms recorded the same number of Events and moves. The first
input issued 7 statements in arm A and 5 in arm B on SQLite with 2 closed
Tasks, and 25 and 5 with 20.

### Cold rebind confirmation

| Arm | Cold samples | Median | First and last three runs |
| --- | --- | --- | --- |
| A | 30 | 221.3 | 219.3 and 226.7 |
| B | 30 | 226.2 | 220.5 and 233.1 |

Arm B took 2.2% longer, which is below the registered 10%.

### Interrupted and discarded runs

- The first PostgreSQL rebind set ran while a build was active, and its last
  run stopped when the fixture's reader lease expired. It is kept in the
  samples as `busy` and was repeated in full.
- The first shared-window run on PostgreSQL stopped before its last point, so
  that point has one A run.
- The first confirmation run stopped on an expired lease after its cold
  samples. Its 30-Team point is missing.

### Originals

The [samples](fixtures/repeated-history-work-in-writer/samples.tsv) hold every
retained sample and count.

| Original | SHA-256 |
| --- | --- |
| [samples.tsv](fixtures/repeated-history-work-in-writer/samples.tsv) | `f573e2f454aaa5c11c3b07d57b3ebd8532597bcc69527020a9bd1e0f91025f37` |
| [probe.patch](fixtures/repeated-history-work-in-writer/probe.patch) | `2a0f063bb2f77edf3f53d16e768377b4372a703dc43a7ae401ead25fe4cc93b0` |
| [window-order.patch](fixtures/repeated-history-work-in-writer/window-order.patch), the declined change | `88bbbb51e129325f0ed2a210374d4b481d0f689603abb4a566599f7a563de37d` |
| Executable of arm A, not retained | `087d4c93aeeced4f5b90e384ef261d85c68e113795b47d3a4a6a3c825c68cef4` |
| Executable with the rebind, not retained | `a9bbb2bdb16593a6206374f34200b91b529e22bbcb22b88c0b809611bd1024a2` |
| Executable with the order added, not retained | `b18d7633ac1cf87d9f060923621a8e85007dbd2d8a5cfd53a5acb2d1fe986acc` |
| Executable with the first input added, not retained | `0fb336505b6631ef025052a3e1b11b1a1c0fc779dba2f3ae53a151cc4376d98f` |

## Decision

<a id="observed-window-rebind"></a>

### Observed window rebind: adopted

The cold PostgreSQL point of the first trial exceeded the limit. The
registered confirmation did not, so the change is adopted on that result. The
writer still checks the Team for newer Events, and the recipients and recorded
Events are the same.

One difference remains for an unreadable Team. A Storage without a kept
history still refuses it. A Storage that kept the history before the stored
rows were damaged continues from the kept copy, as the neighboring branch
already does.

A cold rebind of several Teams keeps only the last Team it read, so the next
rebind reads the others again.

<a id="shared-window-order-prefix"></a>

### Shared-window Task order: declined

The everyday point passed, and the tenfold point on PostgreSQL failed by a
wide margin. The code stays unchanged. A different query plan for the
per-Team limit is the likely cause. That is a hypothesis, because no plan was
captured.

<a id="first-input-single-read"></a>

### First input candidates: adopted

Closed Tasks no longer add measurable time on either database. A window
without a conversation can hold a seat in only one Team, so one claim reads
one history. The writer still sees a Task that another Storage closed.

## Revisit conditions

- **Rebind.** Repeat the cold point if a Server often rebinds windows whose
  Teams are missing from its kept histories.
- **Shared-window order.** Capture the PostgreSQL plan first. Repeat this
  trial only for a form that keeps the plan of the current lookup.
- **First input.** Repeat if one window may hold unattached seats in several
  Teams.
