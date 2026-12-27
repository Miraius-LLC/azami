+++
date = "2026-12-27"
topic = "client"
trial_kind = "latency"
title = "Compare the AWS-LC and ring TLS providers"
status = "On hold"
reason = "The first HTTPS connection rose from 3.6 to 51 ms and the first PostgreSQL 19 TLS connection from 17.6 to 41.8 ms in the macOS comparison. The release keeps ring."
revisit_when = "Repeat the matched first-connection measurement after a candidate removes the startup regression. Check both HTTPS and PostgreSQL against the A/A variation before adopting it."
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

## Candidate build conditions

The candidate locks `aws-lc-rs 1.20.0` and `aws-lc-sys 0.48.0`.
The resolved TLS graph selects only AWS-LC on all four targets below.
The workspace graph may also contain ring for rcgen certificate generation.

| Distribution or target | Existing build tools to use | Build and execution |
| --- | --- | --- |
| macOS arm64 | Apple C/C++ toolchain | Not run |
| Windows x64 MSVC | MSVC C/C++ toolchain, with neither NASM nor CMake installed | Not run |
| Linux x64 and arm64 | GNU C/C++ toolchain | Not run |
| Container image | Tracked Dockerfile, including Linux cross-build routes | Not run |
| Source install | `cargo install --locked` with the target's existing toolchain | Not run |

## First-connection results

The macOS comparison reported these first-connection timings and A/A variation.
The table covers the connection phase only.

| Connection | ring (ms) | AWS-LC (ms) | A/A variation (ms) |
| --- | ---: | ---: | ---: |
| HTTPS | 3.6 | 51 | 0.4 |
| PostgreSQL 19 TLS | 17.6 | 41.8 | 1.9 |

The differences exceed the reported A/A variation for both paths. This
record has no matched startup, RSS, or build-size data for the macOS comparison.
The [native root startup experiment](macos-native-root-startup.md) measures
root loading separately.

## Decision and revisit conditions

Keep ring for HTTPS and PostgreSQL. Put AWS-LC on hold because the added
first-connection time affects fresh CLI invocations. Revisit when a candidate
can bring both connection times back within the A/A variation under matching
conditions.
