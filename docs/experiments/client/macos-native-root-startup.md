+++
date = "2026-12-24"
topic = "client"
trial_kind = "latency"
title = "Measure native root loading in a fresh macOS CLI process"
status = "On hold"
reason = "Native roots added 69.099 ms at the median and 69.626 ms at p95 in the isolated HTTPS read. A native-verification prototype is pending."
revisit_when = "Repeat the 20 paired HTTPS reads with SecTrust and verify OS-installed CA acceptance and rejection of invalid chains and hostnames."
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
The prototype is pending.

## Revisit conditions

Repeat the same 20-pair HTTPS measurement with `SecTrust`. Continue only
if both the median and p95 improve beyond the observed A/A gap and the
end-to-end result meets the existing certificate-validation contract.
Test an OS-installed private CA, an untrusted CA, a mismatched DNS name
or IP, and an expired leaf. Measure the whole command to detect cost
moved from initialization to TLS verification.
