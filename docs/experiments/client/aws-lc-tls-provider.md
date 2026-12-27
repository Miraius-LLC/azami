+++
date = "2026-12-27"
topic = "client"
trial_kind = "latency"
title = "Compare the AWS-LC and ring TLS providers"
status = "On hold"
reason = "First authenticated HTTPS and PostgreSQL TLS connections regressed beyond the A/A variation on macOS. Linux distribution verification is incomplete."
revisit_when = "Reopen with an upstream-supported configuration that preserves the required entropy guarantees, repeat the 40-pair test, and finish Linux distribution checks."
+++

# AWS-LC TLS provider

## Preregistration

Compare `ab0369c1a0a2e48c21c83ba79ba153d3a31f3467` with the commit
introducing this record. Keep the release profile, compiler, machine,
and deployment inputs fixed. Record both source revisions and SHA-256
digests before running. The candidate changes the TLS provider through
the [client configuration](../../../packages/client/src/tls.rs#L17),
[Server PEM loading](../../../apps/server/src/lib.rs#L770), and
[PostgreSQL pool](../../../packages/storage/src/postgres.rs#L657).

Use disposable Server and PostgreSQL instances with the same fixture CA
and input data. Keep TLS versions, roots, SSL mode, certificates, and
ALPN matched. Validate TLS 1.2 and TLS 1.3 with a peer offering only a
classical group. Check hybrid negotiation between two capable peers and
rejection of an unrelated CA, expired certificate, and mismatched name.
Keep the negative verification paths in the existing client and
enrollment tests. Run PostgreSQL with `verify-full`.

For latency, run an A/A control first, then at least 40 valid A/B pairs,
alternating A–B and B–A after warm-up. Run one pair at a time in an
exclusive shared slot. Log start time, load, exit status, and errors for
every attempt. Keep invalid samples and report why they were excluded.
Record median, p95, p99, and spread in milliseconds. Treat p99 as
descriptive. Flag regressions beyond the A/A spread and report smaller
changes as inconclusive when the ordinary variation overlaps.

| Metric | Sample |
| --- | --- |
| CLI process startup | Launch `azami --version` as a fresh process. |
| Server readiness | Start a fresh Server on an isolated ledger and time its first successful readiness response. Apply the same readiness probe to both arms. |
| First HTTPS connection | Time the first authenticated, read-only request with a fresh CLI process and a ready Server. Record the HTTPS connection phase separately from process startup and RPC work. |
| First PostgreSQL TLS connection | With a ready PG instance, measure the first connection through the production SQLx configuration in a fresh process. Exclude unrelated migrations and report the measurement boundaries. |
| Resident memory | Record RSS after Server readiness and after the first request or connection. Use matched observation points and an otherwise idle fixture. |
| Build time and size | Use empty target directories, warm dependency downloads, the same job cap, and matched release builds. Compare elapsed build time and bytes of the distributed executable, archive, and image. |

Record the machine role, CPU, OS, concurrency, load, cache conditions,
exact commands, fixture digests, binary hashes, and sample log checksums
before interpreting results. Preserve failures and runs stopped before
collection. Keep live configuration and ledgers outside the fixture.

## Results from the scheduled verification window

### Conditions

The comparison uses baseline `ab0369c1a0a2e48c21c83ba79ba153d3a31f3467`
and candidate `4b1d80a3f9f3adcc31128ff354bcff26738dbeed`. The candidate
includes the associated fixture corrections. The record update is based on
`41874843baf5d4d6ca9d626322aab17d1f22474e`; its later changes are outside
the timing comparison. Both timed binaries identify their own source
revision as clean. The Mac is an Apple Silicon laptop (10 logical CPUs),
macOS 27.3 (26C62), Apple Clang 21.0.0, Rust 1.100.1. Use one shared slot
for each build or measurement session. Release builds allow three Cargo
jobs, use distinct empty targets after dependency fetch, and run baseline
then candidate. There is one clean build per arm, so build drift remains
possible. Existing CMake was on the Mac's PATH. NASM was absent.

For the process benchmark launch the full CLI with `azami --version`.
For readiness launch `azami server start --config <isolated config>` with
the same certificate and a fresh copy of one migrated, seeded SQLite
Ledger. Start at process launch and end at the first HTTP 200 from its
loopback `/readyz`, checked at approximately 1 ms intervals. Take RSS
from `ps` immediately after readiness and after the first authenticated
request; these are snapshots, not sustained-memory measurements.

The first authenticated HTTPS RPC uses a new process per sample, linking
the same release `azami-client` artifact as the CLI. It calls
`Client::connect` against the fresh product Server using a synthetic
enrolled Worker and an explicit fixture CA. Its internal interval includes
client configuration, TLS and the authenticated enrollment inspection (including protocol negotiation). Its outer
interval also includes process launch. A separate fresh probe uses the
release Rustls and Tokio-Rustls dependencies, the same CA, and ALPN
`h2,http/1.1` to time the TLS handshake after TCP connects. It records the
negotiated group. These two intervals come from separate connections, so
subtracting one from the other would not isolate RPC latency. The helper
has no CLI parsing or normal workstation credential lookup.

The PostgreSQL probe connects with the release SQLx feature set and
`PgConnection::connect_with` semantics, using a fresh process per
sample and `sslmode=verify-full`. The interval includes TCP, TLS and
PostgreSQL login, stopping at connection return before querying
`pg_stat_ssl` to verify that this connection uses TLS. It excludes pool
setup, migrations and the verification query.

Windows uses the already observed x64 MSVC data, with the same Rust
1.100.1 toolchain and three Cargo jobs on one eight-CPU VM. Candidate
`eff2a37a8` built in 538.191 s and yielded 48,258,560 bytes versus
502.356 s and 47,355,904 bytes at `ab0369c1a`, one run each, both exit 0.
That is +7.13% elapsed and +1.91% bytes. NASM, clang and Ninja were absent
from PATH; CMake 4.5.2 was already available. This proves the build did not
ask for another tool in that environment. A CMake-free Windows build
remains unverified. The initial compile of the candidate's Windows client
tests failed on a platform-scoped rcgen dependency. With `4b1d80a3f`
the scheduled S4U Session 0 checks passed all 18 original and candidate
enrollment and TLS cases over dev and release profiles. The initial SSH
credential failure reproduced on the baseline and cleared in S4U
without changing the baseline executable. Those trials are reused.

### Results

| Metric | A/A median absolute Δ / p95 | A median / p95 / p99 | B median / p95 / p99 | Median B−A | Valid A/B pairs |
| --- | ---: | ---: | ---: | ---: | ---: |
| CLI process startup (ms) | 0.793 / 2.043 | 12.238 / 13.923 / 18.092 | 12.367 / 15.151 / 17.221 | +0.193 | 40 |
| Server readiness (ms) | 0.728 / 4.526 | 15.336 / 18.186 / 21.720 | 15.570 / 22.005 / 30.023 | +0.438 | 40 |
| Server RSS after readiness (MiB) | 0.188 / 0.406 | 21.250 / 21.438 / 21.453 | 21.297 / 21.625 / 21.688 | +0.125 | 40 |
| Authenticated first HTTPS RPC (ms) | 0.206 / 0.427 | 3.600 / 4.177 / 4.436 | 51.115 / 52.795 / 54.069 | +47.455 | 40 |
| First authenticated RPC, process-inclusive (ms) | 0.494 / 5.069 | 11.436 / 14.802 / 17.594 | 59.247 / 62.727 / 64.641 | +47.976 | 40 |
| Server RSS after authenticated RPC (MiB) | 0.164 / 0.297 | 23.359 / 23.562 / 23.609 | 24.117 / 24.453 / 24.469 | +0.828 | 40 |
| HTTPS TLS handshake after TCP (ms) | 0.059 / 0.812 | 2.179 / 2.341 / 2.768 | 25.224 / 26.621 / 26.648 | +23.033 | 40 |
| TLS config and TCP preparation (ms) | 0.025 / 0.054 | 0.274 / 0.322 / 0.361 | 0.279 / 0.350 / 0.381 | +0.015 | 40 |
| First SQLx PostgreSQL connect (ms) | 0.546 / 1.908 | 17.555 / 19.573 / 24.130 | 41.837 / 43.740 / 49.596 | +24.466 | 40 |

The successful pair uses the same RSA certificate on both arms. The
isolated PostgreSQL 19 image is the arm64 image at
`sha256:a3b48114862b375a73475637947e96ac529f8833eb805f85e9b3c7257e5f03e8`.
Its two-vCPU guest was on the same Mac. A/A and A/B are separate cohorts,
with 12 A/A pairs followed by 40 alternating A/B and B/A pairs. Two
initial successful warm-up observations are labeled with pair zero.
Per-pair statistics use a median paired delta; the percentile columns
are nearest-rank values. The 95th percentile of absolute A/A paired
deltas describes variation, and the 99th percentile is descriptive.
The PG login uses password authentication and a loopback-only listener.

| Media build | Ring | AWS-LC | Difference |
| --- | ---: | ---: | ---: |
| Mac clean release wall time (seconds) | 261.71 | 278.40 | +16.69 (+6.38%) |
| Mac combined CLI/Server/Worker bytes | 54,761,696 | 56,290,176 | +1,528,480 (+2.79%) |
| Windows clean release wall time (seconds) | 502.356 | 538.191 | +35.835 (+7.13%) |
| Windows combined CLI/Server/Worker bytes | 47,355,904 | 48,258,560 | +902,656 (+1.91%) |

The Mac executable digests were
`2241de8c0bdca95e9dc521d90645248bfbebde82119487278e73b50f9ae8d2a7`
and `7228ce6990336866368a05ae4506d80480074ed57dc0deb7c785956bc72a3915`.
The matching Windows digests were
`db8450b2c32473dcb1919f3a1695d9bb095a519e3ea318979dcf5d6e24a52900`
and `87f49ff3ef5c60afbe543a44eda0267800c55bc55aadb5c303c3a00f5ca04a38`.
The Windows source comparison record and build-session originals have
SHA-256 `739a6b80e0eefbbc4b9aaaa92d23e6901ca909cbc6b74a992ce176ce5fdcfe35`
and `c256215de8eafcd476d106f03c5f597a2c80d75d612379026676c89f020d74f6`.

| Distribution or target | Verification |
| --- | --- |
| macOS arm64 | Both clean release builds succeeded using the existing Apple toolchain. Candidate client TLS tests 4/4, exit 0. |
| Windows x64 MSVC | Both clean release builds succeeded using the existing toolchain, which included CMake. Existing scheduled enrollment and TLS evidence is 18/18. |
| Linux arm64 and x64 | Matched release measurements and a successful build of this candidate on each target are still unverified. The Linux results for the earlier release did not use this provider. |
| Container image | Candidate Linux arm64 tracked Dockerfile was started, then canceled during compilation to prioritize paired measurements. Linux x64 was not started. Image and archive size were not measured. |
| Source install | On macOS, `cargo install --path apps/azami --locked --offline --root <isolated>` installed the clean candidate, exit 0, using the warm target from the clean build. The install time is not a clean build comparison. |

The Mac TLS check includes a successful hybrid TLS 1.3 negotiation,
classical-only peers in both directions with TLS 1.2 and 1.3, and rejection
of the unrelated CA, expired certificate and wrong host in the platform
verifier. The first pilot stopped before samples because it used an
obsolete migration command; the fixture now starts the baseline Server
once to initialize the seed. Its first PostgreSQL container could not
read the staged TLS certificate; file ownership and permissions were
corrected, and the replacement passed `verify-full`. The second pilot
recorded two authentication refusals: a Client registration is not a
valid authority for the chosen Handshake path. The measured harness uses
the read-only, Worker-authenticated enrollment inspection. An intervening
helper build found both test and product artifacts; selecting the
dependencies by the product build fingerprint corrected the helper
without rebuilding either product binary.

[Samples and checksums](fixtures/aws-lc-tls-provider/SHA256SUMS)
include both the failed authentication pilot and the successful pilot.
A dash represents an empty final TSV field, with original digests
preserved separately.
Elapsed and RSS results apply to this machine and fixture. Cross-machine
performance remains undetermined.

The final timed cohort started at 13:05 UTC. The A/A one-minute load was
6.286; A/B spans 6.023–6.742. There were 106 successful observations
including the warm-ups, with no failed or excluded observation in the
final cohort. The separate authentication pilot is excluded and retained.
Both released binaries used the same compilation profile and linker
defaults. The probe linked against their normal dependency artifacts.
The Linux image attempt was interrupted with exit 130. Its builder
attempt is not evidence of a toolchain failure.

### Follow-up: first and second calls in one process

The same release artifacts, CA, and PostgreSQL verification mode were
used in a separate slot. After a two-observation warm-up, 12 alternating
A/B pairs each launched a new process for each probe. Within that process
each probe performed the operation twice. The TLS and authenticated probes
created a new client, TLS configuration and socket each time, without
sharing session resumption state. PostgreSQL made two separately verified
connections. The Server process was fresh for each arm and stayed
running across both authenticated requests. The TLS-only probe ran
after those requests, so its Server was already warm, but its client
process was fresh. The random-number probe made two 32-byte draws from
the normal provider in a separate process without a socket. It timed the
draw and did not record the bytes. This was a diagnostic run with default
entropy behavior.

| Metric | Ring first / second | AWS-LC first / second | AWS-LC paired first−second |
| --- | ---: | ---: | ---: |
| Secure RNG draw (ms) | 0.006 / 0.001 | 24.060 / 0.003 | 24.057 |
| Authenticated HTTPS (ms) | 3.510 / 2.879 | 50.647 / 1.723 | 48.928 |
| HTTPS TLS handshake (ms) | 2.178 / 2.025 | 25.083 / 0.876 | 24.214 |
| PostgreSQL TLS login (ms) | 17.639 / 17.148 | 41.118 / 17.241 | 24.712 |

All 26 observations including warm-up succeeded. Mac one-minute load was
6.016–6.366 for the 24 observations in the comparison. The RNG result
isolates a roughly 24 ms one-time cost without networking. One such cost
accounts for the size of the PostgreSQL gap and the gap when only the
HTTPS client is cold. The fresh-client, fresh-Server gap is approximately
twice as large. The measurements support first-use RNG initialization as
the main cause. They do not directly time the Server's internal RNG call
or isolate the rest of the TLS handshake. [Raw samples](fixtures/aws-lc-tls-provider/repeated.tsv).

The Rust release that enabled CPU-jitter entropy for non-FIPS builds and
the current AWS-LC user guide describe this startup cost. The pinned
`aws-lc-rs` 1.20.0 uses `aws-lc-sys` 0.48.0 and upstream AWS-LC 5.16.0.
The guide describes a non-FIPS build option that changes the available
entropy sources and marks these build variables as unsupported. The
reviewed materials did not identify a supported runtime setting or a
Cargo feature that keeps the same entropy behavior while avoiding the
initialization cost. [AWS-LC release introducing jitter entropy](https://github.com/aws/aws-lc-rs/releases/tag/v1.14.1) ·
[Pinned Rust release](https://github.com/aws/aws-lc-rs/releases/tag/v1.20.0) ·
[AWS-LC build and entropy documentation](https://aws.github.io/aws-lc-rs/resources.html#entropy-configuration).

A build-only choice does not affect a downloaded binary or an existing
installation. A working checkout's Cargo configuration participates in
`cargo install --path`. Ordinary registry or Git installs start
configuration discovery from the user's Cargo home and do not
automatically apply the source checkout's project settings. [Cargo install configuration discovery](https://doc.rust-lang.org/cargo/commands/cargo-install.html#configuration-discovery).

## Decision

Keep the migration on hold and exclude it from the next release. The candidate passed the trust and
compatibility controls and negotiated the hybrid group with its matching
peer. Its first authenticated HTTPS request and first SQLx PostgreSQL
connection were consistently slower than the baseline. Both median
paired differences exceed their A/A p95 absolute variation. The CLI and
Server readiness median paired gaps are inside their respective A/A
variation. RSS after the first authenticated request also increased
beyond its observed A/A variation. The two build-time increases are single
observations. The Mac and Windows executable size increases are measured.

On HTTPS, preparation before starting the handshake remained inside A/A
variation, while the isolated TCP-connected handshake took longer. The
direct handshake negotiates secp384r1 in all baseline measurements and
X25519MLKEM768 in all candidate measurements. Provider and negotiated
group both changed. The experiment does not separate their contributions
or establish the cause of the remaining end-to-end difference. The
PostgreSQL probe measures its full connection and login interval and
does not attribute a portion of that interval specifically to key exchange.

## Revisit conditions

Keep the same two release conditions, fixture CA, SQLite readiness probe,
and PostgreSQL 19 `verify-full` connection. Reopen when an upstream-supported configuration preserves the required
entropy guarantees and can be applied consistently to release builds and
source installs. Repeat the same-process first-use diagnostic with that
configuration, then run the A/A control and at least 40 valid fresh-process
pairs with matching negotiation and TCP conditions. Evaluate whether the median
first authenticated HTTPS and PostgreSQL regressions remain outside each
concurrent A/A p95 absolute spread (0.427 ms and 1.908 ms in this run).
Include a supported Linux arm64 and x64 image verification and a
Windows build with CMake absent when making a no-new-tools claim.
