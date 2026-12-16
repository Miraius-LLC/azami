+++
date = "2026-12-16"
topic = "storage"
trial_kind = "latency"
title = "Decode stored V2 Report facts without a JSON text round trip"
status = "Adopted"
reason = "With the candidate payload type shared by both arms, omitting the JSON text round trip reduced median codec time on 11,800 synthetic rows from 7.357 to 4.914 ms. Independent compatibility tests preserved decoded results and error classes."
+++

# Decode stored V2 Report facts once

## Preregistration

**Question.** Does converting the parsed facts directly into the stored
Report type reduce decode time without changing accepted rows, decoded
facts, rejected rows or Ledger error classes? Keep all Event and envelope
validation. The query, stored JSON, columns, replay and both database
backends stay the same. Target the V2 text round trip at
`packages/storage/src/ledger/report_content.rs:98` in `d04231f8`. Require
all comparison and backend tests to pass. Keep the candidate if paired
median decode time drops by at least 15% and by more than the worst
absolute A/A paired relative change.

**Comparison correction (2026-12-16).** The original plan called for timing
the `d04231f8` decoder. The executed comparison used the candidate's
`v1::Payload` in both arms, varying only the V2 conversion path. The
timings quantify the text round trip with that shared type. The
commit-to-commit timing difference remains unmeasured.

**Fixture.** A fixed 11,800-row Report tail with 11,600 V2 and 200 V1
synthetic rows exercises the Event data shape. V2 inserts a valid fixed
digest, the compact Report object and deterministic IDs. Alternate
Progress and Result. Use the candidate's V1 decoder for the 200 V1 rows
in both arms. This fixture matches the scale of the earlier Team sample. It
does not model its exact distribution or include Team replay, database
execution or transfer in the timing. The untimed compatibility matrix
uses the previous decoder, checks accepted output and error classes, and
includes malformed JSON, V1 and unknown schemas, digest and attribution
errors, duplicate keys, struct sequences, extra fields and large numbers.

**Timing.** In a single optimized test binary and process, use `Instant`
elapsed time. Take eight A/A pairs with the V2 text round trip in both
arms, then eight A/B pairs comparing the text round trip with direct
conversion. Alternate pair order and warm each arm twice. Time the
complete V2 codec and the shared V1 decode across the tail. Separately
time the three V2 codec stages over eight batches each, alternating stage
order. Time JSON envelope parsing, digest validation and typed facts
conversion with required inputs built outside their measured stage.
Preserve per-batch outputs. The independent stage timings need not sum to
the whole-codec median. Record macOS/Linux, architecture, CPU count,
one-minute load, toolchain, profile and binary SHA-256. No database or
network participates in the timing. Stop on output mismatch or failed
fixture execution. Preserve partial attempts.

**Bytes and transfer.** Compute exact PostgreSQL binary DataRow sizes
from all 17 projected values using UTF-8 bytes for text, eight bytes for
each non-null BIGINT, zero payload bytes for NULL, four bytes per field
length and seven bytes per row's message header and column count. Report
payload and framing separately, with an average for each column. This
accounts for the application projection without adding TCP/TLS overhead.
Calculate the ideal transmission floor for 4 MB and the fixture size at
1 Gbit/s, and state which part a narrower projection could change. Keep
full validation and replay as prerequisites for a future wire change.

**Command.** From the checkout root, compile with
`cargo test --locked --release -p azami-storage --lib --no-run`.
Run the produced lib test binary with
`--ignored --exact ledger::report_content::tests::measure_report_decoders --nocapture`.
The test emits the per-batch timings and column byte counts. Use
a shared heavy-check slot and record environment and outputs in the
corresponding fixture directory. Separately run SQLite and disposable
PostgreSQL Report contract tests.

## Conditions

An optimized Storage lib test executable ran both arms with the
candidate's `v1::Payload`. Arm A serializes the parsed V2 facts to JSON
text and parses that text into the candidate type. Arm B converts the
parsed facts directly to that type. Both arms decode the V1 rows with the
candidate's V1 decoder. The independent compatibility test
reconstructs the legacy Report variant, including its object and sequence
representations. The candidate contains the decoder and tests shipped with
this record. [Environment and executable digest](fixtures/report-history-decode-once/environment.txt)

The shared arm64 Darwin development machine had 18 logical CPUs and
one-minute load of 16.14. Builds used two jobs and the timed process used
one thread. Other work was present on the host. The experiment used
repeated in-memory batches with no DB, wire or file I/O in the measured
code. PostgreSQL 19.0 and SQLite were exercised separately for correctness.
The disposable PostgreSQL cluster was stopped, its private socket removed
and its scratch data deleted after the contract test.

## Results

### V2 codec comparison

All 11,800 rows in the fixture matched the independently decoded Event facts.
Both timing cohorts completed all eight pairs with no exclusions. Times
are release-profile wall time per batch. Retired instructions and
allocation counts were not measured.

| Cohort | Pairs | Text round trip median (range), ms | Comparison median (range), ms |
| --- | ---: | ---: | ---: |
| A/A, text round trip in both arms | 8/8 | 7.353 (7.257–7.520) | 7.335 (7.280–7.466) |
| A/B, text round trip vs direct conversion | 8/8 | 7.357 (7.287–7.386) | 4.914 (4.801–5.006) |

With the candidate type shared, removing the text round trip saved
**2.443 ms (33.2%)** in median batch time. A/A paired changes were
−1.54% to +0.53%. Every A/B pair saved 32.0–34.8%. This clears the
registered 15% and A/A gates. The [sample records](fixtures/report-history-decode-once/samples.csv)
retain every timing and calculated byte count emitted by the test.
[Originals SHA-256](fixtures/report-history-decode-once/SHA256SUMS)

### Remaining V2 codec work

Each phase covers 11,600 V2 Reports, with eight independent batches per
phase. The envelope timing also includes releasing the parsed temporaries.
Typed conversion consumes preallocated Values. The phase totals therefore
need not sum to the whole codec time. SQLx row fetch and subsequent Event
validation and replay are outside these three phase timings.

| Rank | Phase | Median (range), ms |
| ---: | --- | ---: |
| 1 | Parse the JSON envelope, including facts and digest string | 3.712 (3.639–3.956) |
| 2 | Convert parsed facts to the typed Report and domain transition | 1.695 (1.683–2.225) |
| 3 | Check digest length and lowercase hexadecimal bytes | 0.268 (0.265–0.279) |

### PostgreSQL row bytes

Widths are calculated for the fixed [history projection](../../../packages/storage/src/ledger.rs#L4207)
with synthetic values. NULL columns still carry a four-byte length.
Each row also has a seven-byte header outside the columns.
[PostgreSQL DataRow format](https://www.postgresql.org/docs/19/protocol-message-formats.html)

| Column | Payload bytes/row | Length bytes/row |
| --- | ---: | ---: |
| `sequence` | 8.00 | 4.00 |
| `event_id` | 26.00 | 4.00 |
| `run_id` | 19.00 | 4.00 |
| `assignment_id` | 12.00 | 4.00 |
| `event_type` | 19.00 | 4.00 |
| `schema_version` | 8.00 | 4.00 |
| `occurred_at` | 8.00 | 4.00 |
| `source_at` | 0.00 | 4.00 |
| `actor_member_id` | 8.00 | 4.00 |
| `actor_role_id` | 8.00 | 4.00 |
| `actor_session_id` | 15.00 | 4.00 |
| `node_id` | 12.00 | 4.00 |
| `command_id` | 28.00 | 4.00 |
| `causation_id` | 0.00 | 4.00 |
| `transition` | 208.46 | 4.00 |
| `actor_kind` | 0.00 | 4.00 |
| `actor_operator_id` | 0.00 | 4.00 |

The payload totals 4,477,600 bytes and the framing totals 885,000 bytes.
That is **5,362,600 DataRow bytes** or **454.46 bytes/row**. Transition
values account for 2,459,800 bytes (54.9% of payload and 45.9% of DataRow
bytes), followed by Command IDs and Event IDs in this fixture. The new
decoder sends the same bytes. Actual row widths depend on the Event mix.

### Transfer at 1 Gbit/s

A 4 MB result has an ideal wire floor of
`4,000,000 × 8 / 1,000,000,000 = 0.032 s`, or **32 ms**. For 4 MiB it is
33.6 ms. This experiment's 5.36 MB fixture has a 42.9 ms floor. A simplified
serial budget using the earlier roughly 24 ms local measurement and
replacing its 8.2 ms transfer-and-driver stage with the ideal 32 ms
transfer is about **48 ms per read**. This omits residual driver cost,
TCP/TLS overhead, round-trip waits and contention. Stages can overlap,
and throughput can run below 1 Gbit/s. The budget is a comparison point
for the supplied local measurement.

At 4 MB, cutting transferred bytes by 25% saves 8 ms of ideal wire
time. Reducing the size of transition values has a plausible payoff
if a practical representation still validates every Event. For scale,
the 64-byte V2 digest string occupies 742,400 payload bytes in this
fixture. A hypothetical 32-byte equivalent would save up to 371,200 bytes
(3.0 ms at 1 Gbit/s before other encoding changes). Omitting an always-NULL
column saves four bytes per row (0.38 ms per column at this size), and
fields that are NULL here may be required by other Event kinds. A
narrower representation must preserve row, attribution and payload
validation, including rejection of corrupt data outside a display page.

## Decision

Adopt direct V2 conversion. The shared-type comparison cleared the
timing gate for removing the text round trip, and the separate
compatibility checks support keeping the stored shape and validation
behavior. Keep avoiding
redundant full reads as the higher-priority network improvement.
SQL, wire and persisted payloads remain unchanged in this change.

The Storage default suite passed 101 tests, including the previous release
encoding checks, and skipped 29 opt-in tests. The focused PostgreSQL 19.0
Report contract passed separately. The release-profile measurement also
passed separately. The full PostgreSQL matrix and workspace check were not
run. Formatting, Storage Clippy, documentation, generated index and
evidence checksum checks passed.

## Revisit conditions

If a representative single-read command still spends materially more
time in transfer than decoding, collect its actual column distribution
and measure the same command over a controlled remote link before
changing stored fields or the projection. Require identical full
historical rejection and replay behavior for both backends.
