+++
date = "2026-12-11"
area = "CLI"
topic = "cli"
kind = "performance"
title = "Reduce CLI runtime startup cost"
status = "Adopted"
experiment = "Compare synchronous help and version output, then a one-worker Tokio runtime for short-lived commands, against the current CLI."
result = "With 30 A/B pairs per case, synchronous help and version saved 8.70–9.39% of instructions. One worker then saved 5.45% for config explain and 5.67% for status against an unavailable endpoint. Output and exits matched."
reason = "Both changes exceeded the preregistered instruction threshold. Keep the default worker count for Server and Worker. Shared-machine elapsed-time variation limits timing claims."
details = "[CLI runtime startup](../cli/startup/cli-runtime-startup.md)"

[[trials]]
date = "Unknown"
topic = "cli"
trial_kind = "latency"
title = "Initial CLI and loopback survey"
status = "On hold"
reason = "The elapsed result was inside A/A variation. The Worker did not renew its lease, and the growing Assignment workload varied with run order."
anchor = "trial-initial-loopback"
revisit_when = "Repeat the fixed help and Formation fixture with verified periodic Worker renewals and matched load. Compare paired first-output time against its A/A p95. For Assignment and read replay, hold history length constant and isolate request RTT before setting an optimization threshold. No numeric cutoff for those follow-ups was recorded."

[[trials]]
date = "Unknown"
topic = "cli"
trial_kind = "wall"
title = "Standalone Rustls roots and plain HTTP client construction"
status = "Declined"
reason = "Only the macOS client-construction case cleared the isolated screen. The observation did not establish faster CLI first output or justify changing transport verification for the release."
anchor = "trial-standalone-client"
revisit_when = "Repeat the locked root-store and client-construction harness with the same allocation and timing boundaries. Revisit only if the first-construction saving meets both preregistered tests (at least 5 µs and above A/A p95) and a paired CLI first-output comparison with fixed inputs shows a repeatable wall-time effect while preserving HTTPS verification, origin validation, and redirect handling."
+++

The [trial record](../cli/startup/cli-runtime-startup.md#trial-record) gives
separate rows for the stopped warm-up, adopted stages, renewed-control
survey, and first-output profiles. Each adopted stage points to its
conditions, case-level results, and original sample checksum.

## Initial survey

The release-profile binary at `3e0e7ef` was measured on an AMD Ryzen 9
9955HX (32 logical CPUs) with Linux, Rust 1.100.1, warmed file caches,
loopback HTTP through a measurement proxy, and a disposable SQLite
database on tmpfs. The concurrent load was about 32–42 on the one-minute
load average during the sampled series. The survey captured 3,300 CLI
invocations and 7,300 HTTP request/response pairs. A Worker sent its
first observation, but the survey harness did not renew its lease.
Every recorded request succeeded. Quiet conditions, TLS, and
long-running Worker behavior were unmeasured.

The default arm of the A/B series recorded initial output p50/p95/p99
of 5.068/6.180/7.350 ms for `--help` and 8.523/10.298/13.657 ms
for Operator `status` (100 launches each). One Tokio worker reduced
the average retired user instructions for help from 3,417,882 to
2,652,178 over 20 measurements per arm. The survey's elapsed-time
comparison was inconclusive under its A/A variation criterion.

## On hold for v0.0.2

- **Assignment creation and replay.** For 100 new Assignments the
  median initial CLI response was 39.535 ms and median summed HTTP
  time was 25.114 ms. Median CreateAssignment RTT rose from 4.342 to
  15.381 ms between the first and last groups of 25. History growth
  and run order varied together. Measure replay and writes separately
  with fixed histories before changing the issuance path.
- **Status and Inbox read replay.** Median request RTT on the short
  Run was 0.815 ms for Operator status and 1.019 ms for Member Inbox
  (100 requests each). The savings from changing replay are unmeasured.
  Compare longer histories before changing the read path.
- **Protocol negotiation and connection setup.** Median Operator
  status Handshake RTT was 0.362 ms (100 requests). Connection
  preparation and TLS were unmeasured. Measure them independently
  before considering connection reuse within an invocation.


## macOS and Linux first-output follow-up

The [first-output profile](../cli/startup/cli-runtime-startup.md#apple-silicon-first-output-profile)
at `e3ef704` used 100 unprofiled timings and 200 profiler launches per
command on each host. The Member reads took longer than Operator status
on both hosts, but their local observation, credential exchange, and read
times were not isolated. Keep the Member path and clap/Fluent startup
changes on hold.

Measure Rustls root-store construction separately from network and
protocol work. Consider skipping that construction for plain HTTP in
v0.0.2 if elapsed time improves and the transport change stays limited
in scope. Preserve HTTPS certificate verification, validated origins,
and redirect handling. Defer a larger change or an inconclusive result.

## Plain HTTP transport and Rustls roots

**Declined for v0.0.2.** The isolated measurement found a small
first-construction cost, but did not establish a shorter CLI response.
Changing the TLS transport path immediately before release would add
risk to certificate verification and origin handling. Keep the current
transport.

The reproduction at `d5c457b5` measures two pairs of operations. The
first compares loading the bundled roots into a Rustls root store with
creating an empty store. The second compares building the current
TLS-capable Hyper client with building a plain HTTP client with the same
client builder settings. The runner opens no sockets. Both arms build
and drop the measured object. This is a standalone harness, with the
same direct transport dependencies as the application. Its separate
lockfile resolves a different Serde patch version.

Run the release harness with Rust 1.100.1, Rustls 0.23.48, and
webpki-roots 1.0.12. Each A/A and A/B series uses 80 pairs of serial
process launches with one timed construction each. It also uses 200
pairs of 32 constructions per arm after 10 warm-up pairs. Alternate
arm order and measure monotonic elapsed time inside the process.
The preregistered screen for considering a change was a median saving
of at least 5 µs per first construction and greater than the A/A
95th percentile of absolute paired differences.

The macOS run used macOS 27.2.1 on Apple M5 Pro (18 logical CPUs).
The Linux run used Linux 7.3.6-3-cachyos on AMD Ryzen 9 9955HX
(32 logical CPUs) in the shared queue. The harness did not set CPU
affinity. One-minute load was 0.72 at entry and 2.33 at exit on macOS,
and 28.10 at entry and 22.95 at exit on Linux. These include the harness
build and measurement period.

| Host | Operation | First construction A / B median (µs) | Paired saving median (µs) | A/A absolute difference p95 (µs) |
| --- | --- | ---: | ---: | ---: |
| macOS | Root store | 0.958 / 0.083 | 0.875 | 0.215 |
| macOS | HTTP client preparation | 8.250 / 1.916 | 6.354 | 1.324 |
| Shared Linux | Root store | 4.669 / 0.341 | 4.238 | 4.331 |
| Shared Linux | HTTP client preparation | 44.448 / 23.745 | 18.139 | 34.763 |

In batches, the paired median savings for root store and client
preparation were 0.152 / 0.772 µs on macOS and 0.544 / 1.070 µs on
shared Linux. The first-construction client preparation difference on
macOS cleared the isolated screen. Its magnitude is about 0.1–0.2%
of the earlier 4–6 ms macOS CLI first-output medians. That ratio gives
scale without predicting the effect on a complete invocation. The
first-construction differences on shared Linux were within the A/A
spread.

The public record gives the library versions, fixture design, and
measurement boundaries. The exact harness, lockfile, preregistration,
logs, and raw samples are outside the public checkout. The table can be
interpreted independently, but the exact run requires those materials.
[Request access](../README.md#raw-records-and-cleanup) using the originals
archive SHA-256
`a75c96757eb9ffda42a230758dadbcbcd84836f6784e7ec4f18bbe00dcd9b604`.

A public reproduction could supply a locked harness or reconstruction
recipe, with the two TLS setup paths, platform, build profile, and the
same allocation and timing boundaries. A replacement harness has not
been verified.

## Trial records for the initial survey and transport follow-up

| Method and outcome | Target | Baseline and candidate | Machine conditions | Results | Reason | Machine dependence | Originals (SHA-256) | Revisit conditions |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| <a id="trial-initial-loopback"></a> Initial CLI and loopback survey · **On hold** | `apps/azami/src/main.rs:27` and `:227` at the measured revision | `3e0e7ef` for both arms, with one Tokio worker in the comparison arm. No separate product candidate. | Linux, Ryzen 9 9955HX, 32 logical CPUs, warmed caches, SQLite on tmpfs and loopback proxy. Shared one-minute load about 32–42. Affinity and VM status not recorded. | 3,300 CLI invocations, 7,300 HTTP exchanges. Help and Operator status: 100 launches each in the displayed arm. One-worker help averaged 3,417,882 → 2,652,178 instructions over 20 measurements per arm. Exact elapsed-time A/A width, A/B paired differences, and pair count: Unverified against the original samples. | The elapsed result was inside A/A variation. The Worker did not renew its lease, and the growing Assignment workload varied with run order. | Undetermined across machines. Host load and the short fixture limit the interpretation. | No initial-run original checksum recorded in this entry. The [renewed-control survey](../cli/startup/cli-runtime-startup.md#second-pass-checksums) has separate checksums. | Repeat the fixed help and Formation fixture with verified periodic Worker renewals and matched load. Compare paired first-output time against its A/A p95. For Assignment and read replay, hold history length constant and isolate request RTT before setting an optimization threshold. No numeric cutoff for those follow-ups was recorded. |
| <a id="trial-standalone-client"></a> Standalone Rustls roots and plain HTTP client construction · **Declined** | `packages/client/src/lib.rs:1711` at the reference revision | `d5c457b5` reference. The alternatives were in a standalone harness. No separate product candidate commit. | Apple M5 Pro/macOS 27.2.1 (18 logical CPUs, load 0.72 → 2.33) and Ryzen 9 9955HX/Linux 7.3.6-3-cachyos (32 logical CPUs, shared queue, load 28.10 → 22.95). No affinity, VM status not recorded. | 80 first-construction pairs and 200 pairs of 32 constructions per series. For first client construction, macOS A/A p95 1.324 µs and A/B paired saving 6.354 µs. Linux A/A p95 34.763 µs and A/B paired saving 18.139 µs. [Both operation results](#plain-http-transport-and-rustls-roots). CLI wall-time benefit: Not measured. | Only the macOS client-construction case cleared the isolated screen. The observation did not establish faster CLI first output or justify changing transport verification for the release. | Observed difference depends on the machine and load conditions. No general CLI benefit was established. | Originals archive `a75c96757eb9ffda42a230758dadbcbcd84836f6784e7ec4f18bbe00dcd9b604` | Repeat the locked root-store and client-construction harness with the same allocation and timing boundaries. Revisit only if the first-construction saving meets both preregistered tests (at least 5 µs and above A/A p95) and a paired CLI first-output comparison with fixed inputs shows a repeatable wall-time effect while preserving HTTPS verification, origin validation, and redirect handling. |
