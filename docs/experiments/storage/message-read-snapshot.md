# Message read snapshots and notice scan restoration

## Preregistration

Compare baseline `ec282484` to the two successive candidates using the
same storage entry points and synthetic fixture on a shared macOS arm64
host. Use the workspace development test profile and pinned Rust toolchain.
Run the same probe twice against the baseline for A/A and twice against
the final candidate, in A1, B1, B2, A2 execution order. Record CPU count,
memory, toolchain, load at each arm, elapsed times, executable and
fixture hashes, and failed or interrupted attempts. Retain the raw data.

Use a fresh local file-backed SQLite database per arm, the default
journal, one enrolled synthetic Node, two Teams, and three pending
Messages on the same Node. Fix the notice deadline so Delivery ID
determines ties. Test exact Message read, inbox read with a one-item
limit, and a notice scan. For each operation discard two warm-ups and
keep twelve samples per arm. Time storage calls only, excluding setup
and writer completion. Alternate idle and concurrent-writer reads.
For the latter, a separate transaction updates a non-body Message field
after acquiring the writer fence and holds it for a scheduled 50 ms.
Record actual writer completion separately. A second connection performs
the read while the writer is open.

Require the same bodies, page shape, ordered notice IDs and attempts,
and results of the existing access tests. Require reads to complete
while the writer fence is held and notice history reads to drop from
three to two per scan. Compare each arm's median and range in
milliseconds. Treat the idle and notice timing changes as inconclusive
if they do not exceed A/A variation. Stop timing if a call fails or
the checked outputs differ, retaining the failed attempt. The test
does not estimate deployment percentiles or network latency.
