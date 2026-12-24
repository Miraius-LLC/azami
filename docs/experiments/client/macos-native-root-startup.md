+++
date = "2026-12-24"
topic = "client"
trial_kind = "latency"
title = "Measure native root loading in a fresh macOS CLI process"
status = "Adopted"
reason = "Direct macOS verification brings the isolated HTTPS read from 77.068 to 9.192 ms at the median, within 1 ms of bundled roots. Unknown, mismatched, and expired certificates are rejected. Windows and Linux load native roots in about 1 to 3 ms and keep that path. OS-installed private CA acceptance is still to be confirmed on a live deployment."
revisit_when = "Revisit if the default verifier rejects a private CA installed in the OS trust settings, or if native loading grows on Windows or Linux."
+++

# Native root startup on macOS

## Preregistration

Measure the elapsed time inside `rustls_native_certs::load_native_certs()`
and the process wall time of an authenticated, read-only
`azami --lang en --json team list --operator` on a loopback HTTPS Server.
The former isolates native certificate discovery and encoding. The latter
includes process startup, TLS verification, and the Team read.

Build the release profile from the tree at `287dd02f9`. Use a temporary
probe for the library call and a temporary benchmark overlay to select
native roots or the bundled WebPKI roots used at `f0ca1c9a`. Keep the CLI,
Server, isolated SQLite Ledger, credential, hostname validation, CA,
and command identical in both arms. Add the one fixture CA in memory to
both root sets. Leave OS trust settings and the live Azami deployment
alone. The overlay belongs only to the benchmark build.

Start the run when the shared build slot is idle and one-minute load is
below 5. Measure 20 fresh processes for native loading. For HTTPS, check
one warm-up per arm, run six same-binary pairs with bundled roots on
both sides, then run 20 pairs, alternating which arm runs first. Compare
stdout byte-for-byte and check every exit. Preserve invalid or interrupted
samples and explain them before drawing a conclusion. Report median and
nearest-rank p95 separately. Treat p95 as descriptive at this sample size.
Consider a prototype only if the HTTPS difference exceeds A/A variation
and is material to a 100 ms read. The prototype must preserve trust in
an OS-installed private CA and reject untrusted or mismatched certificates.

## Conditions

- Apple Silicon Mac, 18 logical CPUs, macOS 27.3, Rust 1.100.1,
  release profile. Both benchmarks used one child process at a time.
- Product tree `1af296701810729300b356db3e7dcdccdfa0200e` is shared by
  `287dd02f97723bddeb7e815e03d69bc68f950c15` and
  `68d4b27fcd097065776fb9a34efe928805770052`. The control uses
  `webpki-roots 1.0.12`, matching `f0ca1c9a`, on this same CLI tree.
  This isolates the root source from CLI and private-CA configuration changes.
- With certificate-file and directory overrides unset, the timed library
  operation enumerates the macOS user, admin, and system trust settings.
  It reads TLS trust settings, DER-encodes certificates, and resolves
  precedence. The timer stops before Rustls parses the roots into its
  store and before any network operation. The callback is
  `packages/client/src/lib.rs:3627` in the measured tree.
- The HTTPS harness uses the existing `private_ca.rs` Server and
  protected-file Operator fixture. The HTTPS command uses the normal
  CLI entry point at `apps/azami/src/main.rs:1594` and the native roots
  callback above. Both arms use the same benchmark binary and validate
  the same leaf and hostname. The fixture CA is added to the roots in
  memory so the harness never has to alter OS trust settings.
  One-minute load for the library probe was 3.72 before and 3.50 after.
  HTTPS one-minute load was 4.82 before and after. The host's shared
  check queue was idle immediately before each measured run.
- The first HTTPS harness stopped in its warm-up before collecting any
  paired samples. It put the root-only language switch after the JSON
  switch, and the CLI rejected the arguments with exit 2. The corrected
  invocation places the language switch first. The first harness run
  returned exit 101.

## Results

| Measurement | Successful samples | Median (ms) | p95 (ms) | Min–max (ms) |
| --- | ---: | ---: | ---: | ---: |
| Native certificate loading only | 20 | 69.548 | 70.121 | 68.994–70.994 |
| HTTPS with bundled roots | 20 | 8.212 | 9.038 | 7.927–9.223 |
| HTTPS with native roots | 20 | 77.311 | 78.664 | 76.665–79.232 |
| Native minus bundled, calculated within each HTTPS pair | 20 | 69.087 | 70.010 | 68.233–70.534 |
| A/A absolute gap within each bundled-roots pair | 6 | 0.204 | 0.300 | 0.017–0.300 |

The difference between cohort medians was 69.099 ms. The difference
between cohort p95s was 69.626 ms. Native loading returned 148
certificates and zero loading errors in all 20 processes. All 52 recorded
HTTPS commands exited 0 and returned identical JSON. The fixture exited
0. Native loading by itself took nearly the whole HTTPS difference on
this Mac.

The full workspace check on the identical product tree at `68d4b27fc`
reported 1,805 passed, 0 failed, and 163 skipped, with exit 0. The
benchmark overlay was outside that check and was removed afterward. The
fixture dropped its isolated Server and credentials at the end. The
effect on other operating systems, Macs, trust-store contents, and
network paths is unmeasured.

- [Native loading samples](macos-native-root-startup-load.tsv) · SHA-256 `d924de98ea20b6245a4a15bd7185e2ac5ce594e7cfc32b813f97a0e4f040f2c4`
- [HTTPS crossover and A/A samples](macos-native-root-startup-https.tsv) · SHA-256 `5bb6523f1eb44ab13284efd336cfdb2d2cc8b388622f8d49a401ea979e023d04`
- Native release probe SHA-256 `48586b2e9d69ca04925ebcf5fb811fa3aab09badad4125475fe5c5a6647a9567`
- HTTPS release CLI with the benchmark overlay SHA-256 `61fa53fdcc9b4b920399559aecc9c3c48529c1145e3280db890ccd0624d07f52`

The maintainer evidence archive retains both run logs, fixture source, and
the final source overlay under SHA-256
`65d131c520ba5c046270e0f9ec98ccc928f06c2f311893245451b43e037fcf4d`.
Contact the maintainers with that checksum to obtain the originals.

## Decision

Keep OS trust as the default. The native-load cost exceeds the A/A
variation by a wide margin on this Mac. Evaluate a narrowly scoped macOS
prototype that delegates HTTPS server-certificate verification to
`SecTrust` at the handshake so the client need not enumerate all roots
up front. Preserve explicit-root handling and certificate-file overrides.
The candidate below met this bar and was adopted at `cc24b5ad2`.

## Revisit conditions

Repeat the same 20-pair HTTPS measurement with `SecTrust`. Continue only
if both the median and p95 improve beyond the observed A/A gap and the
end-to-end result meets the existing certificate-validation contract.
Test an OS-installed private CA, an untrusted CA, a mismatched DNS name
or IP, and an expired leaf. Measure the whole command to detect cost
moved from initialization to TLS verification.

## SecTrust follow-up

On the same date, build a benchmark-only overlay on
`f3f388595005642c857b78d3cf40741b488d0435` in the release profile.
Use `rustls-platform-verifier 0.7.1` for the third arm. Pass the
identical synthetic private CA in memory using
`Verifier::new_with_extra_roots`. The verifier validates the presented
chain and peer name through the Apple Security framework and keeps the
Rustls handshake signature checks. The other two arms retain their
original root sources. The experiment leaves system trust settings in
place and uses the same fixture Server and CLI binary throughout.

Warm each arm once, compare identical JSON output, and run six bundled
A/A pairs before 20 serial trios. Cycle the six orders of the three arms
so each root source runs in different positions. An unrelated root
provided to the SecTrust arm must cause the real CLI read to fail.
The shared check queue was idle at entry. The one-minute load was 4.10
before and after on the same 18-CPU, macOS 27.3 machine.

| HTTPS root source | Successful samples | Median (ms) | p95 (ms) | Min–max (ms) |
| --- | ---: | ---: | ---: | ---: |
| Native root enumeration | 20 | 76.272 | 77.289 | 75.607–78.224 |
| Bundled roots | 20 | 8.123 | 8.623 | 7.600–8.714 |
| SecTrust | 20 | 9.015 | 9.544 | 8.655–9.718 |

All 72 timed commands exited 0 and returned identical JSON.
The A/A absolute paired gap was 0.198 ms at the median and 0.454 ms at
p95. SecTrust saved 67.257 ms at the cohort median and 67.745 ms at p95
relative to native enumeration. The median saving within each trio was
67.194 ms. SecTrust took 0.892 ms more than bundled roots at the median
and 0.921 ms more at p95. The unrelated-CA check failed with
`client_tls_failed`, CLI exit 11. The fixture exited 0.

The timing supports trying direct platform verification in the macOS
HTTPS client. The proof covers an in-memory fixture CA and a rejected
unrelated CA. Qualification still requires a private CA installed in
the OS trust store, mismatched names, expired leaves, and the existing
explicit-root paths. The benchmark overlay was removed after the trial.

- [Three-arm HTTPS samples](macos-native-root-startup-sectrust.tsv) · SHA-256 `4630150a4e2c46f5cf3ca544a8cb99e967e0709766351c3d5aa797a502466c16`
- Benchmark release CLI SHA-256 `4477bc5177319d7f5468c1e1dd6ad72e2edfc34caefec7ab529a95dc5874a6d4`
- Overlay archive SHA-256 `ceee3071699ba4a26e6076609f7282283f0beae07cee5cd36193c8e54137f040`

## Repeat on the updated CLI tip

Repeat the library and three-arm probes on the same Mac. For the
library-only run, use a standalone release binary with the same
`rustls-native-certs 0.8.5` and macOS dependencies pinned by the CLI
lockfile. Each invocation is a fresh process. Rebuild the HTTPS
fixture from `33f1bed926485d1cdf342d1c9e4d4e55d8ff2f26` with the same
benchmark overlay, trust conditions, six A/A pairs, and 20 trios.
The shared check queue was idle at both starts. One-minute load was
1.86 before and after the library run and 4.51 before and after HTTPS.

| Measurement | Successful samples | Median (ms) | p95 (ms) | Min–max (ms) |
| --- | ---: | ---: | ---: | ---: |
| Native certificate loading only | 20 | 67.168 | 68.289 | 66.465–69.027 |
| HTTPS with native root enumeration | 20 | 77.257 | 77.892 | 76.442–78.007 |
| HTTPS with bundled roots | 20 | 8.071 | 8.397 | 7.673–8.407 |
| HTTPS with SecTrust | 20 | 9.089 | 9.707 | 8.784–9.813 |

The library call returned 148 certificates and zero loading errors in
every process. All 72 timed HTTPS commands exited 0 with identical
JSON. A/A absolute paired gap p95 was 0.228 ms. SecTrust saved about
68.17 ms at the cohort median and 68.19 ms at p95 versus native root
enumeration. The median saving within each trio was 68.008 ms. The
unrelated-CA probe again failed with `client_tls_failed`, CLI exit 11.
The fixture exited 0. The result reproduced the earlier latency gap
on the same Mac. The benchmark overlay was removed afterward.

- [Repeat native loading samples](macos-native-root-startup-load-repeat.tsv) · SHA-256 `44eefa54eb7467552c5307c167083edffccae78ccbd599ce26bf8e4081cc1b4d`
- [Repeat HTTPS samples](macos-native-root-startup-https-repeat.tsv) · SHA-256 `2bb033b94ffd8da2b4bbf0da805d6a44001c2b6edd2e513207ef0597286bc5f2`
- Benchmark release CLI SHA-256 `bf37bae7358752167dab5cae5bec6bcf513a8318e43894014e1c457cbcbcf315`

## Default macOS verifier candidate

The implementation candidate at
`cc24b5ad24dd23752c09780b43aea0b39877deaf` is based on
`33f1bed926485d1cdf342d1c9e4d4e55d8ff2f26`. It delegates the macOS
default HTTPS path to the platform verifier. Explicit Rustls roots and
certificate-file or directory overrides retain their existing path.
`rustls-native-certs` also remains the default on Windows and Linux.
Cargo's target graphs confirmed the platform verifier is macOS-only.

Repeat the 20-trio release fixture on the candidate tree with a temporary
overlay. Add the same synthetic CA to each arm in memory. Preserve the
system trust settings. The SecTrust arm uses the same verifier as the
candidate, with its extra-root constructor for the fixture. The
shared check queue started empty, and one-minute load was 4.94 before
and after the HTTPS run.

| HTTPS root source | Successful samples | Median (ms) | p95 (ms) | Min–max (ms) |
| --- | ---: | ---: | ---: | ---: |
| Native root enumeration | 20 | 77.068 | 78.874 | 76.334–79.006 |
| Bundled roots | 20 | 8.198 | 9.191 | 7.672–9.261 |
| SecTrust | 20 | 9.192 | 9.949 | 8.762–10.169 |

All 72 measured commands returned identical JSON and exited 0. The
absolute A/A paired-gap p95 was 0.827 ms. SecTrust added 0.994 ms to the
bundled cohort median and 0.758 ms to its p95, within the registered
5 ms bound. Within each trio the median saving against native enumeration
was 67.923 ms. The HTTPS fixture rejected an untrusted chain, name
mismatch, and expired leaf via SecTrust with `client_tls_failed` and exit
11. Eight repository TLS integration cases passed on the implementation
without the overlay, including default unknown-CA rejection, file-root
override, and a provisioned CA passed through the client API. The CLI
already rejects the retired `--ca` flag. Acceptance of an OS-installed
private CA remains unverified because the fixture leaves the OS trust
store untouched.

- [Candidate HTTPS samples](macos-native-root-startup-prototype.tsv) · SHA-256 `41118f2672ea78785cf885da130dcaa894f7189df505c71bd817f80fe8800f30`
- Benchmark release CLI SHA-256 `aaeb61ccc7b3ff48bf411cc446486570126f7e6818be302f3f568a173b2aa9c9`
- Overlay archive SHA-256 `2fb52ee0b8217914748e208c4a314dfb7f8f994b34e1125593b00046082f7929`

## Native loading on Windows and Linux

### Preregistration

Use the same standalone release probe and time only
`rustls_native_certs::load_native_certs()`, the call used by
`packages/client/src/tls.rs:45` at
`3aa37614872ed7838786bb0c8c4e12499dd3e096`. Run 20 fresh
processes serially on each host, with `SSL_CERT_FILE` and
`SSL_CERT_DIR` unset. Use Rust 1.100.1 and `rustls-native-certs 0.8.5`.
Measure the median and nearest-rank p95, count certificates and load
errors, and record the load immediately before and after. No warm-up,
network connection, or trust-store changes.

### Conditions

- Linux x86-64 KVM guest, 32 logical CPUs, AMD Ryzen 9 9955HX,
  Linux 7.3.6. The shared check runner admitted the build and trial
  immediately. The 1-, 5-, and 15-minute load averages were
  0.19, 0.28, and 1.77 both before and after.
- Windows x86-64 QEMU guest, 8 logical CPUs, Windows build 26200,
  MSVC target. The probe used a non-elevated interactive session.
  System CPU busy was 1% before and 6% after. Processor queue length
  was zero at both readings.
- Both cohorts ran one process at a time with the same probe source
  as the macOS native-load cohort above. Process startup and adding
  certificates to the Rustls root store are outside the timer.

### Results

| Platform | Samples | Median (ms) | p95 (ms) | Min–max (ms) | Certificates per process | Load errors |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Windows | 20 | 3.078 | 3.885 | 2.908–4.495 | 28 | 0 |
| Linux | 20 | 1.177 | 2.169 | 1.080–2.267 | 113 | 0 |

All 40 processes exited 0. These are single-host baselines with
different OS trust stores and CPU conditions. No paired A/A or
alternative verifier comparison was run on either host.

- Windows release probe SHA-256 `9262ebd615beba3c9ed4e3e7905a93bf242a85f712a75316c9fc1db4aaa689dc`
- Linux release probe SHA-256 `a30095f6c0834eadf91c01771ea2053a60c60cc1dbe150c5439b3b28924e55a9`
- [Windows native loading samples](native-root-startup-windows-load.tsv) · SHA-256 `4114ed1a6228bf82e891bc8e6f3b52481dec2c3addf0628728248d5ae0839e92`
- [Linux native loading samples](native-root-startup-linux-load.tsv) · SHA-256 `aa1187e1f2e1c8acac13c1031c56063846eac3696198c52795ee8aface60137a`

### Decision

Keep these measurements as baselines. They do not change the macOS
comparison or the adoption criteria above.

### Revisit conditions

If an alternative verifier is proposed for either platform, repeat
this 20-process probe with the same OS trust store and add a paired
end-to-end HTTPS comparison with correctness checks.

## Integration candidate

Bring the implementation to the CLI integration base
`6702dd9af0a50042f58d976116c6a32be11325b2` as
`647669ad05d947a4bcd86c2bcacfe60b0e464bdd`. Repeat the release fixture
with six bundled A/A pairs and twenty trios. The shared check queue
was idle, and one-minute load was 2.56 before and after the run.

| HTTPS root source | Successful samples | Median (ms) | p95 (ms) | Min–max (ms) |
| --- | ---: | ---: | ---: | ---: |
| Native root enumeration | 20 | 76.026 | 77.805 | 75.401–78.985 |
| Bundled roots | 20 | 8.093 | 8.968 | 7.607–9.079 |
| SecTrust | 20 | 9.204 | 9.983 | 8.763–10.170 |

All 72 timed calls returned identical JSON and exited 0. The absolute
A/A paired gap p95 was 0.360 ms. SecTrust added 1.111 ms to the bundled
median and 1.015 ms to its p95, both within the 5 ms acceptance band.
The median saving over native enumeration within each trio was
66.654 ms. SecTrust rejected the untrusted CA, mismatched name, and
expired leaf with `client_tls_failed` and exit 11 in all three cases.
The fixture exited 0. The accepted chain used the isolated extra root.
The OS-installed private-CA case was left unverified.

- [Integration HTTPS samples](macos-native-root-startup-integration.tsv) · SHA-256 `c9122d9956bc612fcc27e6ea76d280ab2d30ac9000aa06727fc9515bb343aebe`
- Benchmark release CLI SHA-256 `7be442cecb9313853c3ba709a532c69a2ed6625c08e4cbc67a310ca45a49149c`

The regular macOS client suite checks the platform verifier with a trusted
control, an unknown issuer, a mismatched hostname, and an expired leaf.
The fixture adds its trust anchor for the test only.
