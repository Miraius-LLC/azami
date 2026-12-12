# Server replacement drain

Preregistered on 2026-12-11.

## Question and decision rule

Does an open Worker Delivery subscription use most of the default nine-second
request drain? Measure the API and health listeners separately and distinguish
their drain time from Ledger reader retirement and replacement startup.

Test the existing nine-second setting and a two-second candidate. Keep a
two-second grace for requests that can finish during drain, followed by the
existing outer shutdown budget. Adopt only if the held-subscription median
improves by at least five seconds in both databases, above the largest A/A
pair difference, and all normal stop, readiness, and recovery checks pass.
A deploy must preserve Delivery and Receipt identities and avoid duplicate
records or injection. Revisit the candidate if any acceptance check fails,
any measured held-subscription trial fails to observe the stream, or A/A
shows more than 500 ms of paired variation. This experiment measures
process replacement from signal to readiness. It excludes build, package
retrieval, backup, and incompatible schema changes.

## Fixture and samples

- Source baseline: `449b1a775471bff27d0bfc233dd666d9676e9383`. Build
  the checked-in `azami` binary in the development profile with the
  instrumented shutdown stages and the same integration fixture in both
  conditions. Record the two build identities and binary digests before
  their respective runs.
- Run sequentially on one Linux x86-64 host against a disposable local
  SQLite file and a disposable PostgreSQL 19 cluster. Use loopback HTTP,
  the same readiness probes, ephemeral ports, and synthetic credentials.
  Check host load at collection time and report shared-host interference.
- Use the `worker_receipts` test binary. The idle condition opens no Worker
  subscription. In the held condition keep a live enrolled Worker's
  Delivery subscription open until the first server exits. Poll readiness
  on the new process until it returns HTTP 200. Use the same origin and
  Ledger in each replacement pair. Check shutdown log phases and both exit
  statuses. Record failed trials and unsupported or unobserved boundaries
  without substituting a successful run.
- Collect two A/A pairs per database and connection condition using the same
  baseline binary. Collect two A/B pairs in A/B then B/A order using the same
  fixture after A/A. The first slot for each connection condition follows an
  unmeasured setup replacement for that database. Treat percentiles from this
  sample as descriptive only. Bound readiness polling and each process
  shutdown to 15 seconds. Run the existing pending Delivery and receipt
  recovery regressions on both databases after changing the grace.

## Results on 2026-12-11

All 32 planned samples reached readiness. Both processes exited
successfully in each sample, and both listener completions and the
old Ledger reader retirement were recorded. The benchmark used the
development profile, Rust 1.100.1, Linux x86-64, an AMD Ryzen 9 9955HX
(32 logical CPUs), and two Tokio workers per server process. The host
was shared. The one-minute load averages at setup were 99.38 (A/A)
and 65.61 (A/B). The measurement ran sequentially with no competing
work started by the fixture. The readiness probe retries every 20 ms
after a failed attempt. SQLite was bundled SQLite 3.54.1. PostgreSQL
was 19.0 over an isolated Unix socket.

| Condition | Build commit | Azami binary SHA-256 |
| --- | --- | --- |
| A, 9 s | `2790dc28899249e9790ae240ade0c888e2547b60` | `1e4fb06ed93a2c3e4d89a8bbcc54a2e895f2218337a8b08b22080ddfaff231f6` |
| B, 2 s | `46518511f02f91098ddcff8c21a97dc618598965` | `63726bcd9588b0cdb34c97f95873e25cfb89d2be5d46762f95a669f5fcf94196` |

Use `cargo test --locked -p azami --test worker_receipts
measure_server_replacement_drain -- --ignored --exact --nocapture`.
The opt-in fixture uses the current binary for both A/A slots unless
`AZAMI_DRAIN_BASELINE` and `AZAMI_DRAIN_CANDIDATE` point to preserved
builds. To select the disposable PostgreSQL cohort, set
`AZAMI_DRAIN_USE_POSTGRES=1` and supply a validated
`AZAMI_TEST_POSTGRES_REPORT_E2E_URL` with
`AZAMI_TEST_POSTGRES_DISPOSABLE=1`. The warm-up was one unmeasured
startup and shutdown per database and cohort.

### Signal to replacement readiness

Values are in milliseconds. The p50 is the median and p95 and p99
use nearest rank. With two or four samples, the tails are descriptive
maxima.

| Database | Subscription | Cohort | n | Min | p50 | p95 | p99 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| PostgreSQL 19.0 | none | AA 9 s | 4 | 66 | 97 | 137 | 137 |
| PostgreSQL 19.0 | none | AB 2 s | 2 | 100 | 105 | 110 | 110 |
| PostgreSQL 19.0 | none | AB 9 s | 2 | 105 | 105.5 | 106 | 106 |
| PostgreSQL 19.0 | open | AA 9 s | 4 | 9106 | 9132 | 9211 | 9211 |
| PostgreSQL 19.0 | open | AB 2 s | 2 | 2087 | 2102 | 2117 | 2117 |
| PostgreSQL 19.0 | open | AB 9 s | 2 | 9103 | 9197 | 9291 | 9291 |
| SQLite | none | AA 9 s | 4 | 38 | 47 | 78 | 78 |
| SQLite | none | AB 2 s | 2 | 43 | 45 | 47 | 47 |
| SQLite | none | AB 9 s | 2 | 38 | 46.5 | 55 | 55 |
| SQLite | open | AA 9 s | 4 | 9054 | 9104 | 9142 | 9142 |
| SQLite | open | AB 2 s | 2 | 2044 | 2064 | 2084 | 2084 |
| SQLite | open | AB 9 s | 2 | 9039 | 9055 | 9071 | 9071 |

The largest A/A pair difference was 105 ms. With an open subscription,
the A/B median improvement was 6991 ms on SQLite and 7095 ms on
PostgreSQL. Idle A/B timings were within the observed A/A variation.
With an open subscription, the API listener took 9000–9003 ms at 9 s
and 2001–2003 ms at 2 s. In those samples, the health listener took
0–0 ms and reader retirement took 1–17 ms. The API always had one
connection in this condition. The health listener and Ledger retire
did not account for the nine-second wait.

### Sample timings

Each row contains the measured stop boundaries for one replacement.
All time columns are in milliseconds.

| DB | Cohort | Open | Pair | Slot | Grace | API | Health | Retire | Old exit | New ready |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| sqlite | AA | false | 1 | 1 | 9000 | 0 | 0 | 1 | 9 | 39 |
| sqlite | AA | false | 1 | 2 | 9000 | 0 | 0 | 4 | 9 | 38 |
| sqlite | AA | false | 2 | 1 | 9000 | 0 | 0 | 4 | 11 | 78 |
| sqlite | AA | false | 2 | 2 | 9000 | 2 | 3 | 7 | 25 | 55 |
| sqlite | AA | true | 1 | 1 | 9000 | 9002 | 0 | 12 | 9019 | 9054 |
| sqlite | AA | true | 1 | 2 | 9000 | 9001 | 0 | 2 | 9012 | 9074 |
| sqlite | AA | true | 2 | 1 | 9000 | 9000 | 0 | 1 | 9043 | 9142 |
| sqlite | AA | true | 2 | 2 | 9000 | 9002 | 0 | 3 | 9020 | 9134 |
| pg19 | AA | false | 1 | 1 | 9000 | 0 | 0 | 3 | 9 | 66 |
| pg19 | AA | false | 1 | 2 | 9000 | 0 | 0 | 8 | 13 | 101 |
| pg19 | AA | false | 2 | 1 | 9000 | 0 | 0 | 2 | 11 | 93 |
| pg19 | AA | false | 2 | 2 | 9000 | 0 | 0 | 7 | 19 | 137 |
| pg19 | AA | true | 1 | 1 | 9000 | 9001 | 0 | 7 | 9019 | 9137 |
| pg19 | AA | true | 1 | 2 | 9000 | 9001 | 0 | 6 | 9023 | 9127 |
| pg19 | AA | true | 2 | 1 | 9000 | 9002 | 0 | 14 | 9023 | 9106 |
| pg19 | AA | true | 2 | 2 | 9000 | 9003 | 0 | 10 | 9024 | 9211 |
| sqlite | AB | false | 1 | 1 | 9000 | 0 | 0 | 1 | 8 | 38 |
| sqlite | AB | false | 1 | 2 | 2000 | 0 | 0 | 4 | 14 | 43 |
| sqlite | AB | false | 2 | 1 | 2000 | 0 | 0 | 2 | 9 | 47 |
| sqlite | AB | false | 2 | 2 | 9000 | 0 | 0 | 5 | 16 | 55 |
| sqlite | AB | true | 1 | 1 | 9000 | 9002 | 0 | 4 | 9018 | 9071 |
| sqlite | AB | true | 1 | 2 | 2000 | 2003 | 0 | 2 | 2011 | 2044 |
| sqlite | AB | true | 2 | 1 | 2000 | 2002 | 0 | 6 | 2015 | 2084 |
| sqlite | AB | true | 2 | 2 | 9000 | 9002 | 0 | 2 | 9013 | 9039 |
| pg19 | AB | false | 1 | 1 | 9000 | 0 | 0 | 10 | 21 | 106 |
| pg19 | AB | false | 1 | 2 | 2000 | 0 | 0 | 3 | 15 | 100 |
| pg19 | AB | false | 2 | 1 | 2000 | 0 | 0 | 5 | 11 | 110 |
| pg19 | AB | false | 2 | 2 | 9000 | 0 | 0 | 3 | 10 | 105 |
| pg19 | AB | true | 1 | 1 | 9000 | 9001 | 0 | 6 | 9014 | 9103 |
| pg19 | AB | true | 1 | 2 | 2000 | 2001 | 0 | 6 | 2018 | 2087 |
| pg19 | AB | true | 2 | 1 | 2000 | 2003 | 0 | 17 | 2029 | 2117 |
| pg19 | AB | true | 2 | 2 | 9000 | 9003 | 0 | 8 | 9020 | 9291 |

The measurement logs have the following SHA-256 digests.

| Log | SHA-256 |
| --- | --- |
| aa-sqlite | `88eb6289e189e69e16c867f87a7695f8d467f61428ce189e69751ccfef0b0904` |
| aa-pg19 | `d7c3321129ed759a327a7399d367b4137a8bb05d30060429bfa952df9fc03202` |
| ab-sqlite | `7b02af442b0f48944b7bb2ce4b59b9b11db7d47a69d31f5eeea11caecd67a2cc` |
| ab-pg19 | `4e13af512014fe6c88828fb288b4a35a72715256f25fa962ec3cb46112fc8581` |

### Trial record

The 2026-12-11 decision concerns process replacement before
`c59a8b75` added explicit Delivery subscription closure at shutdown.
The two-second drain remains the request grace limit. The test does
not give the replacement duration of the later implementation.

| Method and outcome | Target | Baseline and candidate | Machine conditions | Result and sampling | Reason | Machine dependence | Original evidence (SHA-256) | Revisit conditions |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Paired 9 s versus 2 s graceful replacement with and without a live Worker subscription; **Adopted**. | `apps/server/src/lib.rs:45,603–607` and `apps/azami/tests/worker_receipts.rs:342` at the measured builds. | Source baseline `449b1a77`. A `2790dc28`; B `46518511`. | Shared Linux host. VM status and CPU affinity were not recorded. Linux x86-64, Ryzen 9 9955HX, 32 logical CPUs, two Tokio workers per server, disposable local databases. One-minute loads at setup were 99.38 for A/A and 65.61 for A/B. No concurrent work was started by the fixture. | Signal to readiness, ms. Two A/A and two A/B pairs per database and subscription condition. Largest A/A pair difference 105 ms. Open-subscription A→B medians: SQLite 9055→2064; PostgreSQL 9197→2102. Idle medians: SQLite 46.5→45; PostgreSQL 105.5→105. See the sample table for each slot. | Open-stream gains exceeded 5000 ms and the A/A spread in both databases. The final recovery checks passed. The first PostgreSQL Report attempt timed out before replacement and was retained separately. | Undetermined outside this host and workload. The former hold-open behavior was directly observed. | The four measurement-log digests are listed above and were rechecked. Recovery evidence below has separate digests. | Adopted. Revisit with the same fixture if acceptance fails, a held stream is unobserved, or paired A/A variation exceeds 500 ms. |

### Recovery verification and decision

With the two-second grace, run the same three recovery contracts on
SQLite and on isolated PostgreSQL 19.0:

| Contract | SQLite | PostgreSQL 19.0 |
| --- | --- | --- |
| Accepted hook Receipts persist while the server is absent and replay once after graceful server stop and Worker replacement | 1 passed | 1 passed |
| Committed unadmitted Deliveries reappear after a new subscription, with the original Delivery identity and input fence | 1 passed | 1 passed |
| A Report with a dropped committed reply recovers with the same command ID after replacement | 1 passed | 1 passed in a fresh isolated database |

The first PostgreSQL Report attempt timed out before the original server
received the initial Report. The test had yet to trigger replacement.
A fresh isolated database run passed with the same candidate and test.
The cause of the first timeout is unverified. It occurred before the
request drain could affect the Report, so it does not invalidate the
measured drain or the subsequent recovery result. Both runs are retained
in the verification evidence.

Use a two-second request drain. The two seconds still give in-flight
requests a chance to finish. A request that outlives that grace may
lose its connection, so the replacement relies on the stable-ID retry
and recovery contracts exercised above. Keep the outer shutdown budget
and Ledger reader retirement behavior. The loopback fixture isolates
drain from the two-host TLS acceptance and from end-to-end deployment
time.

The verification and timing logs have separate digests. The initial
PostgreSQL verification includes the timeout before replacement.

| Verification evidence | SHA-256 |
| --- | --- |
| SQLite Delivery | `928b064c12d0c99b867f783423b41587eac76512eebbd3e9ae69ecd762a6db2f` |
| SQLite Receipt | `bd98bfa91404ce101baf9e6130ee2c8ea229d186777594cba9ec7e35e1b532c8` |
| SQLite Report | `ff2729fb62a89b517dc3edefe46b1b229db09686400b5432661d44ae1d55aa3a` |
| Initial PostgreSQL verification | `5fb4e2022005393bf9e2ea324ad7a3fd443f08b69ad0a0b44d9f98038dc26d5a` |
| Fresh PostgreSQL Report | `b23d3de2c5da8927f2598341b5e4aeac36d6203577512be585f932fdb21b9a8e` |

The fixture stopped and reaped its child processes, released its
temporary listener ports and SQLite files, and the isolated PostgreSQL
runner stopped its clusters. The child-process fixture releases its
reserved loopback ports before binding and between restarts. A concurrent
process taking either port causes a fixture startup failure. The runner retained the failed trial's
disposable PostgreSQL directory for diagnosis. The measurement and
verification logs were preserved separately from the fixtures.

See [Raw records and cleanup](../README.md#raw-records-and-cleanup) for access to restricted evidence.
