+++
[[trials]]
date = "2027-01-02"
topic = "storage"
trial_kind = "latency"
title = "Full Team history reads although the history is kept, on SQLite"
status = "Adopted"
reason = "At 85,000 Events the four entries fell from 374 to 391 ms to 0.3 to 0.6 ms and read no recorded Event."
anchor = "warm-entries"

[[trials]]
date = "2027-01-02"
topic = "storage"
trial_kind = "latency"
title = "Full Team history reads although the history is kept, on PostgreSQL 19"
status = "On hold"
reason = "The medians fell from 166 to 188 ms to 3.4 to 5.6 ms, but the A/A difference of one entry was 25.5% in both repeated rounds. The registered limit is 25%, so the result is inconclusive."
revisit_when = "Repeat the warm entries once under a new registration on a quiet machine, with the A/A limit applied as written there."
anchor = "warm-entries"

[[trials]]
date = "2027-01-02"
topic = "storage"
trial_kind = "latency"
title = "Read a Team ahead of the writer when a seat moves to a new conversation"
status = "Adopted"
reason = "At 85,000 Events the writer hold of a cold move fell from 358.5 to 7.9 ms on SQLite and from 175.3 to 17.2 ms on PostgreSQL 19, and the whole call changed by less than 1%."
anchor = "cold-move"

[[trials]]
date = "2027-01-02"
topic = "storage"
trial_kind = "latency"
title = "Read a Team ahead of the writer when a window attaches"
status = "On hold"
reason = "The writer hold met the rule on both databases, but the PostgreSQL 19 rounds are inconclusive under the registered A/A limit. The prototype also predates the shared way to read ahead."
revisit_when = "Rebuild the prototype on the adopted read ahead of the writer and compare it once on both databases under a new registration."
anchor = "cold-attach"

[[trials]]
date = "2027-01-02"
topic = "storage"
trial_kind = "latency"
title = "Delay of an unrelated write beside full history reads"
status = "On hold"
reason = "SQLite did not show the delay. PostgreSQL 19 showed it at 85,000 Events in rounds that are inconclusive under the registered A/A limit."
revisit_when = "Repeat it with the PostgreSQL 19 warm entries, and start the background claim at the same interval in both arms."
anchor = "light-write"
+++

# Full history reads of a large Team

## Preregistration

Registered on 2027-01-01 before any run below.

### Question

An everyday Server ran for about 8.5 hours with one active Team of 78,000 to
85,000 Events. It logged 95 full history reads of more than one second and 20
writer holds of more than one second. Four short statements that read no
history finished 0.13 to 0.21 seconds after a full read. That Server has two
CPUs and reaches PostgreSQL over TCP on another machine.

The hypothesis has two parts. Several paths read and replay every Event of a
Team although the Server already keeps its committed history. Decoding and
replaying those rows also occupies a runtime thread, so unrelated writes and
Messages wait.

### Arms and inputs

- **Arm A.** Commit `56ea5bb92`.
- **Arm B.** The same probe on the candidate commit, named in the results.
- **Large point.** One Team with 44 seats and 85,000 Events. Task cycles make
  up 60% and Message records 40%, as in
  [the everyday-scale record](repeated-work-at-everyday-scale.md).
- **Everyday point.** Three Teams with 30,000 Events each.
- **Databases.** SQLite and a disposable PostgreSQL 19 with SCRAM passwords.
  The database runs on the same machine as the probe. Absolute times are
  therefore expected to be shorter than on the everyday Server.
- **Runtime.** Two Tokio worker threads, as on the everyday Server.

### Measurements

1. **Warm entries.** With the history kept in memory, prepare an entry by Team
   name under the writer, prepare one by binding under the writer, look up a
   recorded command, and claim a Task failure notice. Record the writer hold,
   the wall time, and the history rows read.
2. **Light write beside a full read.** One task repeats the Task failure notice
   claim. Another records an unavailable delivery every 50 ms. Record the wall
   time of the second write.
3. **Cold attach.** Empty the kept histories and attach a window that already
   holds its seat. Record the writer hold, the whole call, and the wait of a
   second writer that starts at the same time.

Each run takes 10 samples per path after two warm-up calls, 5 for cold attach,
and 100 light writes. Runs follow the order A, B, B, A, twice, for 40 warm
samples, 20 cold samples, and 400 light writes per arm. The two A halves give
the A/A difference. The load average is recorded beside every run. No build
runs during the samples.

### Decisions

- **Warm entries.** Adopt the change of a path if its median hold or wall time
  at the large point falls by at least 50% and 100 ms on both databases, and
  it reads no Event it already keeps. Decline it if its everyday median rises
  by more than 5% and 1 ms.
- **Light write.** The claim that full reads delay unrelated work holds if the
  light write's 95th percentile in arm A is at least twice its value without
  the full reads. Report both arms in any case.
- **Cold attach.** Adopt reading ahead of the writer if the median hold at the
  large point falls by at least 50% and 100 ms on both databases while the
  whole call grows by no more than 10%.
- **Stop.** Discard and repeat a round once if the A/A difference exceeds 25%.
  Report it as inconclusive if the repeat does too.

A path that fails its rule stays as it is and is recorded as declined. Writer
checks of the seat, the credential, and the live observation stay inside the
writer in every candidate. No cache, setting, or index is added.

### Amendment before the measured runs

Registered on 2027-01-01. One trial run of arm A on SQLite checked that the
probe works. The machine was busy, with a load average between 46 and 98, so
its times are not used. No other arm had run.

- **Third arm.** Arm B holds the changes to warm reads. Arm C adds reading
  ahead of the writer for a cold attach. The cold attach rule compares C with
  B, and the warm rule compares B with A.
- **Order.** Each database runs A, B, C, C, B, A, twice. Sample counts per arm
  stay as registered.
- **Second writer.** It starts 5 ms after the attach, so that the attach holds
  the writer first. It records an unavailable delivery.
- **Machine.** The runs take the turn that this machine's test runner gives to
  heavy checks. Other windows may still compile at low priority, so the load
  average is recorded before and after every run.

### Second amendment before the measured runs

Registered on 2027-01-01, still before any measured run. A review of the
changes to warm reads asked for four follow-ups, one of which keeps every Team
that a single write reads instead of only the last one. Arms B and C do not
contain the follow-ups and stay as built. The warm points read Teams that are
already kept, and the cold attach reads a single Team, so the registered
points do not exercise that follow-up. This trial therefore says nothing about
a cold start with several Teams in one window.

### Third amendment, for a further comparison

Registered on 2027-01-02, after the first round and the second SQLite round of
arms A, B, and C, and before any run of the arms below. A review pointed out
that moving a seat to a new conversation in the same window is a separate
path. It still replays a Team under the writer when no history is kept, and a
refused move then loses what it read. None of the arms above measures it.

- **Arm D.** The warm-read changes merged with the current `develop`, commit
  `d0f4b6961`.
- **Arm E.** Arm D plus reading the Team ahead of the writer for that move.
- **Points.** The large and everyday points, each with a window that one
  Member holds. Every call moves the seat to a new conversation.
- **Samples.** Five cold moves with empty kept histories and five warm ones,
  each after two warm-up calls. A second writer starts 5 ms after each move.
  Record the writer hold, the whole call, and the second writer's wait.
- **Order.** Each database runs D, E, E, D, twice, for 20 samples per arm.
- **Decision.** Apply the cold attach rule to E against D. Decline E as well
  if the warm everyday median of the whole call rises by more than 5% and 1 ms.
  The stop rule applies to the two D halves.

### Fourth amendment, for the SQLite light write

Registered on 2027-01-02, after all runs above and before any run below. Arm B
gave the SQLite light write a 95th percentile of 96 ms at the large point and
120 ms at the everyday point, against 0.3 ms in arm A. The suspected cause is
the probe: its background loop claims again at once, so a faster claim writes
far more often.

- **Arms.** Arm A is `56ea5bb92`. Arm F is the current `develop`, commit
  `b90686b34`. SQLite only, at both points.
- **Conditions.** Each run takes 100 light writes, 50 ms apart, under four
  background loads. *Alone* has none. *Back to back* is the loop used above.
  *Spaced* starts the same claim every 410 ms at the large point and every
  135 ms at the everyday point in both arms, about one claim of arm A.
  *Other writes* repeats only the two statements that reset the claim. Neither
  arm changes those statements.
- **Order.** A, F, F, A. Record the number of background loops, the median, the
  95th percentile, and the maximum. Other builds may run.
- **Decision.** The probe is the cause if the 95th percentile of *spaced* in
  arm F is at most twice that of arm A or within 1 ms of it, and *other writes*
  raises the 95th percentile of arm A to at least 10 ms. If *spaced* stays slow
  in arm F, the product is the cause and needs a fix first.

## Conditions

- **Revisions.** Arm A is `56ea5bb92`. Arm B is `188ec4447`, and arm C is arm B
  with an uncommitted prototype in `attach_window_session`. Arm D is
  `d0f4b6961` and arm E is `bd3829b91`. Every arm adds only the probe. The
  [probe patch](fixtures/large-team-history-reads/probe.patch) applies to arm D.
  Arm F is `b90686b34`, and the
  [light write patch](fixtures/large-team-history-reads/light-write.patch)
  applies to it.
- **Targets.** `packages/storage/src/ledger.rs:217` opens a Team history read,
  `packages/storage/src/ledger/writer_history.rs:591` reads ahead of the
  writer, `packages/storage/src/ledger/rebind.rs:229` moves a seat, and
  `packages/storage/src/ledger/enrolled_seats.rs:775` attaches a window.
- **Machine.** Apple M1 Max, 10 cores, 64 GB, macOS 27.3, Rust 1.101.0,
  release profile, two Tokio worker threads. CPU use was not restricted.
- **PostgreSQL.** PostgreSQL 19 in a container on a local VM with 2 CPUs and
  3 GB, with SCRAM passwords.
- **Load.** The table gives the one-minute load average around the runs.

| Round | Load average | Use |
| --- | --- | --- |
| SQLite 1 | 7.9 to 27.3 | Kept. Every A/A difference was 15% or less. |
| SQLite 2 | 24.7 to 61.4 | Discarded. A/A differences were −72% to +136%. |
| PostgreSQL 1 | 11.3 to 59.5 | Discarded. Everyday A/A differences were 32% to 124%. |
| PostgreSQL 2 | 16.0 to 171.1 | Discarded. Large A/A differences were −52% to −73%. |
| SQLite 2, repeated | 3.3 to 8.0 | Kept. Every A/A difference was 7% or less. |
| PostgreSQL 1, repeated | 3.6 to 6.9 | Inconclusive. One entry differed by 25.5%. |
| PostgreSQL 2, repeated | 3.7 to 6.6 | Inconclusive. One entry differed by 25.5%, and by 46% at the everyday point. |
| D and E, SQLite | 4.9 to 10.3 | Kept. Every D/D difference was 8% or less. |
| D and E, PostgreSQL | 4.2 to 19.4 | Kept. Every D/D difference was 12% or less. |

Other builds ran during the discarded rounds. They were paused for the
repeated rounds and for arms D and E.

## Results

Values are medians in milliseconds, with the 95th percentile in parentheses.
The PostgreSQL columns of arms A, B, and C come from the two inconclusive
rounds and support no decision.

<a id="warm-entries"></a>

### Warm entries

Each value is the wall time of 40 samples.

| Entry | Point | SQLite A | SQLite B | PostgreSQL A | PostgreSQL B |
| --- | --- | --- | --- | --- | --- |
| By Team name | Large | 390.9 (473.7) | 0.41 (0.53) | 170.8 (190.1) | 3.47 (3.88) |
| By binding | Large | 382.3 (440.5) | 0.46 (0.71) | 188.0 (202.3) | 3.40 (3.86) |
| Recorded command | Large | 380.5 (496.9) | 0.55 (0.76) | 171.5 (176.5) | 3.42 (3.55) |
| Task failure notice | Large | 373.6 (427.4) | 0.29 (0.48) | 165.6 (173.9) | 5.55 (5.99) |
| By Team name | Everyday | 131.5 (141.4) | 0.12 (0.25) | 73.4 (78.0) | 3.33 (3.98) |
| By binding | Everyday | 380.3 (460.8) | 0.48 (0.64) | 151.9 (193.1) | 4.44 (5.71) |
| Recorded command | Everyday | 123.1 (143.8) | 0.17 (0.38) | 56.7 (65.9) | 3.06 (3.82) |
| Task failure notice | Everyday | 122.9 (144.0) | 0.34 (0.43) | 59.4 (68.8) | 5.53 (6.75) |

Arm A read 85,051 history rows per call at the large point. At the everyday
point it read 30,015 rows, and 90,045 rows for the entry by binding. Arm B read
none on either database.

On PostgreSQL the entry by Team name took 149.5 and 187.6 ms in the two A
halves of the first repeated round, and 150.0 and 188.2 ms in the second. The
cause is unknown.

<a id="cold-move"></a>

### Cold move to a new conversation

Each value has 20 samples.

| Measure | Point | SQLite D | SQLite E | PostgreSQL D | PostgreSQL E |
| --- | --- | --- | --- | --- | --- |
| Writer hold, cold | Large | 358.5 (381.7) | 7.85 (8.80) | 175.3 (185.6) | 17.2 (19.5) |
| Whole call, cold | Large | 358.6 (381.8) | 355.9 (362.8) | 176.8 (187.3) | 178.4 (188.2) |
| Second writer, cold | Large | 386.5 (397.8) | 0.11 (0.20) | 173.5 (183.5) | 31.4 (43.7) |
| Writer hold, cold | Everyday | 119.0 (121.3) | 3.04 (3.52) | 61.8 (72.0) | 11.6 (15.4) |
| Whole call, cold | Everyday | 119.1 (121.3) | 119.7 (123.3) | 63.2 (73.1) | 65.7 (73.3) |
| Whole call, warm | Large | 9.04 (9.84) | 8.70 (9.31) | 17.3 (18.8) | 16.8 (18.6) |
| Whole call, warm | Everyday | 3.80 (4.11) | 3.73 (4.15) | 10.1 (11.8) | 10.3 (12.1) |

<a id="cold-attach"></a>

### Cold attach

Each value has 20 samples.

| Measure | Point | SQLite B | SQLite C | PostgreSQL B | PostgreSQL C |
| --- | --- | --- | --- | --- | --- |
| Writer hold | Large | 357.2 (425.1) | 6.38 (7.37) | 167.4 (175.7) | 9.40 (10.1) |
| Whole call | Large | 357.3 (425.2) | 382.0 (442.3) | 168.6 (177.5) | 171.9 (190.1) |
| Writer hold | Everyday | 118.9 (148.4) | 1.91 (2.50) | 53.8 (56.1) | 4.89 (5.72) |
| Whole call | Everyday | 119.0 (148.5) | 121.5 (165.6) | 55.2 (57.4) | 59.9 (64.0) |

<a id="light-write"></a>

### Light write beside a full read

Each value has 400 samples. "Beside" runs the Task failure notice claim at the
same time.

| Arm and point | SQLite alone | SQLite beside | PostgreSQL alone | PostgreSQL beside |
| --- | --- | --- | --- | --- |
| A, large | 0.29 (1.95) | 0.16 (0.26) | 11.2 (22.9) | 13.7 (111.2) |
| B, large | 0.28 (1.60) | 1.57 (96.3) | 11.0 (26.7) | 2.70 (5.46) |
| A, everyday | 0.26 (1.52) | 0.16 (0.33) | 10.8 (23.7) | 6.90 (22.3) |
| B, everyday | 0.34 (2.06) | 1.56 (119.7) | 11.0 (25.6) | 2.53 (4.99) |

The slow SQLite tail in arm B comes from the probe, not from the change. The
fourth amendment tested this. Each value below has 200 samples, and the loads
were between 4.7 and 10.2.

| Background load | Point | A | F | Loops per run, A | Loops per run, F |
| --- | --- | --- | --- | --- | --- |
| Alone | Large | 0.17 (0.57) | 0.24 (2.41) | 0 | 0 |
| Back to back | Large | 0.16 (0.50) | 1.63 (132.5) | 13 to 15 | 9,961 to 10,820 |
| Spaced | Large | 0.16 (0.23) | 0.19 (0.41) | 13 | 13 |
| Other writes | Large | 4.49 (359.6) | 3.62 (373.4) | 58,761 to 62,043 | 40,097 to 45,528 |
| Alone | Everyday | 0.32 (1.69) | 0.18 (0.31) | 0 | 0 |
| Back to back | Everyday | 0.14 (0.83) | 1.63 (126.8) | 41 to 42 | 9,379 to 12,750 |
| Spaced | Everyday | 0.14 (0.21) | 0.20 (0.35) | 38 | 39 |
| Other writes | Everyday | 4.60 (577.3) | 1.79 (169.2) | 56,837 to 90,884 | 36,835 to 48,077 |

With the same number of claims, the 95th percentile of arm F stays within
0.2 ms of arm A. Writes that the change does not touch cause the same tail in
arm A when they repeat without a pause. The longest light write then took
1.9 seconds in arm A and 1.5 seconds in arm F. A SQLite writer that waits for
the lock can therefore lose it many times to another writer that never pauses.
That was already true before the change.

### What the everyday Server log can support

The assignment of the 95 logged reads to entries is an estimate from the code
paths. About 83 match loading a Team for the Server, 11 match an entry by Team
name, and the last is an attach or a read that waited behind another. The
local times here are shorter than on that Server, as the registration
expected.

### Limits

- No run covers a cold start with several Teams in one window.
- An entry that has only a binding still waits for its turn to replay, even
  when the history is kept.
- Repeating a command older than the latest one still rebuilds its state under
  the writer.

### Originals

The probe source is in the patch above. The raw samples and the probe
binaries' digests are kept in the project's evidence store. Each digest covers
the runs of one round in file name order. Ask the maintainers for access.

| Original | SHA-256 |
| --- | --- |
| SQLite 1 | `1c82261ccdaf87de3a1801f4fa56731396cb0cdf7ffb5c1396f3bb31c50dd571` |
| SQLite 2, discarded | `8cda89c46f79fb6328f090e29c1ed207e8aba6f7f0917d40d399e1d6cd0cc9c6` |
| SQLite 2, repeated | `cbb50c8beb74cc309d9862e6c96ae3a09a0c4291d04532b7d6a32b8dea846075` |
| PostgreSQL 1, discarded | `40648c2dd162ad28d61a0317736e6e5472769a628f55f8e910d71587649128f3` |
| PostgreSQL 2, discarded | `451861ce3b5d2924e9a5ccfebddfd85655506d121937556e264cc78af98566e0` |
| PostgreSQL 1, repeated | `b7097b3c0c2b0e8e1d2066210909f251cf457d93114cbd078a7af58f9334b9ca` |
| PostgreSQL 2, repeated | `7717457889fa264c3d8dbc81337a431ddba1febcc4690aaf8a8075e4d73258a8` |
| D and E, SQLite | `36122b069b9bcb30ef067b5093c44148418442577323b3a18e49f393126a374b` |
| D and E, PostgreSQL | `629bb526430617ed06fc75fc1b7dd70b13abd1eb25cab2141906e0b76306c911` |
| Light write check | `ae2d1569e9589b15b92c814171318ac82bbfc6c0fd16584195b2d5a1c5130ea0` |
| Light write binary, arm A | `8255866df7744eecd73d1417c28ccf260f9602a2be2170b22561e282f16f9948` |
| Light write binary, arm F | `3e7e0536905f61518032b10487cb21677552cc164d63a4d07cd3b1a0f2577a72` |
| Probe binary, arm A | `8063c2997f1bef1a521825ca7f500b56c67ae431bbb07329d906786a845ca67f` |
| Probe binary, arm B | `055e34dd81bf87b72ad8600cbbdd1acb710152084059bf16b6a702c7b89fd9ea` |
| Probe binary, arm C | `aff118b5ea0827845745f346de6907bcbab1393ad19b87c76de98d16577c4445` |
| Probe binary, arm D | `de636756527ff2f685e02ad9b4dac6f17bca58464adbce9409e437511af45716` |
| Probe binary, arm E | `865f18333c188212d366ca6ddbde8a089192c347829f9222b9ec4141d617e8f9` |

The outcome depends on the machine for absolute times. The number of history
rows read does not.

## Decision

- **Warm entries, SQLite: adopted.** All four entries meet the rule, and no
  everyday median rose.
- **Warm entries, PostgreSQL 19: inconclusive.** The repeated rounds passed the
  registered 25% limit by half a point. The difference between the arms is far
  larger than that, but the limit is applied as registered. The change stays in
  the product, because it reads no recorded Event on either database and no
  median of these entries rose.
- **Cold move: adopted.** The hold fell by 98% on SQLite and 90% on PostgreSQL.
  The whole call changed by −0.7% and +0.9%. The warm everyday median changed
  by −0.07 ms and +0.16 ms.
- **Cold attach: on hold.** Arm C is not in the product.
- **Light write: on hold.** The registered claim fails on SQLite. On PostgreSQL
  it holds only at the large point, in inconclusive rounds.
- **SQLite light write in arm B: caused by the probe.** Both parts of the rule
  in the fourth amendment are met, so the product needs no fix for it.

## Revisit conditions

Register one new trial before running it. It covers the warm entries on
PostgreSQL 19, and the cold attach on both databases with a prototype that uses
the adopted read ahead of the writer. Use the same points, sample counts, and
rules, and pause other builds.
