+++
date = "2026-12-15"
topic = "worker"
trial_kind = "diagnosis"
title = "Diagnose managed Worker startup with software SHA-256"
status = "Adopted"
experiment = "Reproduce the Linux admission timeout by selecting the portable SHA-256 backend, then check a SHA-256-only development profile override."
result = "The portable backend reproduced the 15-second admission timeout. With the development profile override, the same Linux test passed and opened initial admission 2.18 seconds after starting the host."
reason = "Optimizing the existing SHA-256 implementation keeps the same image checks within the existing deadline on the tested Linux configuration."
anchor = "preregistration"
+++

# Managed Worker startup with software SHA-256

## Preregistration

After reproducing the failure, test whether optimizing only the SHA-256
dependency in the development profile allows admission with the portable
backend. Use the same source revision with only the profile override as the
candidate. Preserve image verification, the 15-second fixture deadline, and
the production child handshake. Accept the candidate if the same Linux test
reaches admission and passes with software SHA-256 forced.

Use one execution per configuration for this reproduction. The fixture
creates a disposable server, socket, and two copies of the freshly built
application. Sample the time from host startup to original admission and
record the exit outcome. The samples diagnose the deadline failure.

## Conditions

- Baseline source is `b92e5a9`. The candidate is that revision with this
  record's `Cargo.toml` profile override. Test entry point is
  `apps/azami/tests/worker_receipts.rs:1459`.
- Linux x86-64 development host, Ryzen 9 9955HX with 32 logical CPUs, Rust
  1.100.1, development build of about 201 MiB, isolated HOME, and a separate
  checkout. Builds and tests ran at nice 10 with Cargo limited to eight
  jobs. Other builds shared the host. A load snapshot between the software
  baseline and candidate was 16.24, 24.96, 20.85 over 1, 5 and 15 minutes.
- Base command was `cargo test --locked -j 8 -p azami --test worker_receipts
  managed_worker_replaces_child_after_installer_disconnect_and_preserves_receipt_socket
  -- --exact --nocapture`. The software runs used a Rust compiler wrapper
  that added `--cfg 'sha2_256_backend="soft"'` only to SHA-2 0.11.3.
  The default run could use the host's SHA instructions.
- The software baseline binary SHA-256 was
  `64d747286b53237e4dfb96242b2ca836be5f29f978e18557bbf7577d37b57466`.
  The candidate binary SHA-256 is in the recorded output. The default
  baseline binary digest and A/A variation were not measured.

## Results

| Configuration | Copy complete to both fixture digests | Initial admission after host start | Outcome |
| --- | ---: | ---: | --- |
| Linux CI at `b92e5a9` | 8.96 s | Timed out at 15 s | Failed before the first provider snapshot |
| Linux development host, default backend | 4.97 s | 8.93 s | Passed |
| Linux development host, portable backend forced | 10.97 s | Timed out at 15 s | Same assertion and no provider snapshot |
| Linux development host, portable backend and profile override | 1.87 s | 2.18 s | Passed, including replacement and receipt socket continuity |

The fixture fingerprints both copied executables before its startup
deadline begins. Within that deadline the host hashes the selected entry,
hashes its pinned copy, and checks the fingerprint reported by the child
before forwarding the first admission request
(`apps/azami/src/managed_worker.rs:252`, `:424`, `:996`, and `:1130`).
The software configuration alone reproduces the Linux failure before the
provider is contacted. The default Linux run completes the same path
without systemd. CI did not log the CPU features used by the SHA backend.

The Linux sample counts are one per configuration. The stage times are
descriptive under concurrent load. The comparison does not estimate a
failure rate or release-build latency.

## Decision

Optimize the SHA-2 0.11 package in the development and test profile.
Maintain image verification and the existing test budgets.

## Revisit conditions

If the same admission assertion fails again, capture the startup phase and
SHA backend of the failing build before attributing the failure.

See the [recorded Linux output](managed-startup-sha256.txt), SHA-256
`d05b32fb9501f1470d1e919a8eb9322dded62d123b73e232aef4f8ec780e95da`,
and the [first CI run](https://github.com/Miraius-LLC/azami/actions/runs/49414056587)
and [instrumented CI run](https://github.com/Miraius-LLC/azami/actions/runs/49417617637).
The disposable Linux checkout and build artifacts were removed.
