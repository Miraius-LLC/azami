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
