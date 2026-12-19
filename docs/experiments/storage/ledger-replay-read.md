# SQLite ledger reads during replay

## Registered protocol

The baseline is `91e382d324cddebc0688b344c4287f2176f59458`. The working
hypothesis is that SQLx row fetching and extraction account for more of the
read overhead than the v1 payload decoder. Measure the production read and
reducer together, and use isolated probes to locate the extra work. The
diagnostic probes separate raw SQLx fetch (including SQLite row
materialization and worker transport), named row extraction, JSON parsing,
and conversion from the frozen payload type to domain transitions. They
estimate each stage independently and need not add up to the full read.

Test one change after localization: if named extraction is substantial,
replace SQLx column-name lookups in this fixed projection with ordinal
lookups. Keep the SQL projection, row types, validation order, SQLite
schema, v1 payload codec, and returned events and errors intact.
The 1,000-event fixture uses one start and 999 member-seat events, matching
the original synthetic workload. Use one read-only process at a time on the same
CPU, the same database bytes, a warm connection and statement cache, and
the same Rust release build settings. Count `instructions:u` first and
capture wall time as supporting evidence. The primary sample is one process
performing 32 reads and replays. The process performs one warm-up before
the loop and emits a normalized result. Use one installation of each
binary and identical runner arguments.

Collect seven baseline A/A pairs before candidate measurement. Freeze the
largest absolute paired instruction difference as a percentage of the
first sample. Stop if it exceeds 2% or a pair has different output or an
invalid counter. Then collect nine A/B pairs in alternating AB/BA order.
Adopt if the median relative reduction exceeds both the frozen A/A width
and 3%, the reduction exceeds the frozen width in at least eight pairs,
and all normalized output, compatibility tests and error contracts agree.
Otherwise record a hold. Record wall time without using it to decide.

## Reproduction

Use [the probe source](fixtures/ledger-replay/replay_measurement.rs) in
the revisions recorded for this experiment. The probe uses the Ledger
fixture writer available at those revisions. In a disposable checkout,
place it at
`packages/storage/src/ledger/v1/replay_measurement.rs` and append
`#[cfg(test)] mod replay_measurement;` to
`packages/storage/src/ledger/v1.rs` as a two-line declaration. Build the
storage unit test binary for each revision:

```sh
cargo test --locked --release -p azami-storage --lib --no-run
```

Set `baseline` and `candidate` to the respective executable paths
printed by Cargo. Use a fresh SQLite file and one CPU for all runs:

```sh
export AZAMI_REPLAY_DB=fixture.sqlite
test_name=ledger::v1::replay_measurement::measure_replay_stages
AZAMI_REPLAY_STAGE=init taskset -c 30 "$baseline" \
  --exact "$test_name" --ignored --nocapture --test-threads=1
AZAMI_REPLAY_STAGE=read-replay taskset -c 30 perf stat --no-big-num \
  -e instructions:u -- "$baseline" \
  --exact "$test_name" --ignored --nocapture --test-threads=1
```

Use the same invocation with `candidate` for B. The diagnostic baseline
rounds substitute `setup`, `sql`, `row`, `json`, `codec-setup`, `codec`,
`codec-total`, `replay`, and `read-replay` for the stage, reversing that
order in even rounds. Each stage begins with the same fixture creation in
memory, warm-up reads, and event and projection assertions. Subtract
`setup` within a round to estimate the repeated work. For the codec
conversion subtract `codec-setup`, which also builds the input payload
vectors. Divide the paired diagnostic differences by 32,000 events and
report their medians and ranges. The primary comparison uses the full
process counter, including setup and test harness overhead.

Normalize test output by keeping nonempty lines and removing the libtest
completion time. Each successful sample checks all stored event fields
against the fixture in the common setup. The replay modes additionally
check the complete reconstructed projection in every repetition.

## Baseline results

On December 7, 2026, the run used an AMD Ryzen 9 9955HX with affinity to
logical CPU 30, Linux 7.3.6-3-cachyos, Rust 1.100.1, SQLx 0.9.1, and
perf 7.3.7. Cargo used the locked release profile and four build jobs.
Samples ran serially with one libtest thread, a current-thread Tokio
runtime, and a SQLite worker. The host had other workloads. One-minute
load ranged from 57.65 to 59.62 during baseline samples. Wall time
includes the effect of that load.

The v1 ledger fixture file SHA-256 was
`0629a09c39097d2f048ea1a393b5f33b0ae78a87bc83f72ddc727ec7f8a26da0`.
The baseline executable SHA-256 was
`a3e50cb3ff96ea9cb737d1deb7bdba147360d6b6c674d8a26ff7baf7cabfe52f`.
The fixture file digest identifies the exact file used for the comparison.
A fresh migration can give different database bytes for the same events.

All seven A/A pairs matched on normalized output. Perf displayed no
counter multiplexing. The paired changes ranged from −0.185879% to
+0.048514%. The frozen A/A maximum absolute change is 0.1858784053%.
The median full-process count was 908,483,811 instructions and the median
elapsed time was 263.1 ms over the 14 A/A processes.

| Diagnostic boundary | Median instructions/event | Range over five rounds |
| --- | ---: | ---: |
| SQLx fetch including SQLite and row transfer | 17,039 | 17,035–17,039 |
| Extract the named columns into the typed row | 5,735 | 5,734–5,738 |
| Parse v1 JSON into a payload | 2,119 | 2,115–2,119 |
| Convert the v1 payload into a transition | 87 | 86–91 |
| Parse and convert through the v1 decoder | 2,146 | 2,145–2,146 |
| Replay the in-memory history | 2,689 | 2,685–2,690 |
| Read and replay through the storage API | 26,775 | 26,742–26,818 |
| Read-and-replay minus in-memory replay | 24,086 | 24,053–24,128 |

The SQLx fetch boundary is the largest measured stage. It contains the
SQLite statement, value materialization, transfer from the worker, and
collection and release of raw rows. The probe did not separate those
costs. Named extraction accounts for about 21% of the measured
read-and-replay loop and is large enough to test a change within the read
adapter. The results apply to this warm, synthetic history with one stored
transition shape dominating the workload.

## Candidate results

The candidate maps the fixed SQLite `SELECT` projection to `EventRow`
by column position. It uses SQLx's checked column extraction for each
field and the same SQL, schema-version check, v1 decoder, and validation
steps. The measured `packages/storage/src/ledger.rs` Git blob was
`202af846608bdedac077d22cafa688f1c4bb9c03`. The candidate executable
SHA-256 was
`424cb31f2bcad9527ebc201981b74802457e8b9572fae19d2d1a281fea27e39e`.

| Full process, 32 read-and-replay iterations | A median (range) | B median (range) |
| --- | ---: | ---: |
| Retired user-mode instructions | 908,813,529 (907,176,279–909,763,676) | 855,906,230 (855,187,334–856,211,701) |
| Elapsed time (ms) | 290.3 (257.2–394.8) | 298.5 (275.4–413.4) |

The median paired instruction reduction was **5.86%**, with reductions
of 5.62% to 5.90% over nine AB/BA pairs. All nine reductions exceeded
both 3% and the frozen A/A width. Every sample exited successfully and
produced the same normalized output. The SQLite fixture digest matched
before and after measurement. The dataset contains every sample. One-minute host
load during A/B ranged from 87.75 to 92.43. The adoption decision uses
the instruction counter. The elapsed measurements include scheduling
and I/O effects on the shared machine.

The paired measurement meets the performance criterion for using
positional column extraction. The remaining dominant measured cost is
the combined SQLite and SQLx fetch boundary. Production replay
frequency and the effect on histories with different transition mixes
were not measured.

[Per-process samples](fixtures/ledger-replay/samples.csv) contain all 77
recorded instruction counts, elapsed times, host loads, and normalized
output digests. A running percentage of 100 denotes a perf sample with
no displayed multiplexing.

Sample CSV SHA-256: `352fbc0cf3737acc84a365b069f2d6dfed4957f6333ed01b8294627a063114a0`.

## Compatibility checks

`mise run check` exited 0. The workspace test run passed 69 tests with
one skipped, including the [frozen v1 compatibility test](../../../packages/storage/tests/storage.rs#L267),
which reads golden payloads and checks the bytes written by the codec.
The run also passed the ledger's unfamiliar-schema rejection test.
The codec, migrations, and golden v1 payload fixture match revision
`4d129cf` byte for byte.
