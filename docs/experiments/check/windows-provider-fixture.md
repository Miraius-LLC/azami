+++
date = "2026-12-24"
topic = "check"
trial_kind = "wall"
title = "Replace shell startup in the Windows provider shutdown fixture"
status = "Adopted"
reason = "Approval arrived sooner in all three paired Windows trials and the same disconnect and job reaping checks passed."
+++

# Replace shell startup in the Windows provider shutdown fixture

## Preregistration

Compare the existing two-PowerShell process tree with a provider and child
hosted by the test executable. Use the same Windows VM, test profile, test
filter, approval request, pipe disconnect, cancel and interrupt assertions,
and provider and descendant exit assertions. Keep the 15-second interaction
deadline and five-second descendant deadline. Measure time from provider launch
to approval, from approval to interaction return, and from return through job
reaping. Use the same temporary phase timestamps on both revisions.

Build the same binary target at each revision and time only the exact test
after compilation. Run one baseline/baseline pair and three alternating pairs
of baseline and candidate, serially. Keep every result, including failures.
Adopt if candidate approval and total times improve beyond baseline variation
and all candidate assertions pass without extending a deadline. Stop if the
fixture changes the process hierarchy or misses any existing assertion.

## Conditions

- Baseline code was `c7eeeb83dee92de2b16e0bfeb453fa37872b151e`.
- Candidate code was `73980670893d25c8a20e4b07141c95231e421277`.
- The test entry point is
  [owned_codex.rs](../../../apps/azami/src/owned_codex.rs), line 4063
  at the candidate revision.
- The Windows 11 Pro VM used build 26200 with eight QEMU virtual CPUs,
  Rust 1.100.1, and Nextest 0.9.154. The tests ran serially after compilation.
  Four processes matched Cargo, rustc, or Nextest at measurement start.
  Concurrent activity was not controlled or measured throughout.
- Both timing binaries ran the exact test with `--nocapture` and the same
  temporary parent-side probes. The probes were removed for the final
  Nextest run. Compilation and the PowerShell process wait were excluded
  from the test duration measured by libtest.

```text
mise exec -- cargo nextest run --locked --profile ci -p azami --bin azami -E "test(=owned_codex::tests::worker_pipe_disconnect_cancels_approval_and_reaps_provider_job)" --test-threads 1
```

## Results

The two A/A trials differed by 24.574 ms to approval and by 0.03 s total.
All five baseline samples and all three candidate samples exited 0.
Each A/B pair saved 293.097–303.853 ms to approval and 0.28–0.32 s
in total test time.

| Phase | Baseline median | Candidate median |
| --- | ---: | ---: |
| Launch to displayed approval | 312.451 ms | 17.863 ms |
| Approval to interaction return | 14.594 ms | 12.235 ms |
| Interaction return through job reaping | 2.023231 s | 2.023092 s |
| Libtest duration | 2.39 s | 2.08 s |

The uninstrumented candidate passed the focused Nextest run in 2.050 s
with exit 0. The GitHub Windows logs recorded 14.691 s at `abc10251e`
(pass) and 16.011 s at `afd954a01` (failure at the 15-second interaction
deadline). Those logs contain no phase timings. The local results locate
the saving before approval and leave the existing shutdown grace period
visible in both versions. They do not identify how the 16.011 s was spent
on GitHub. Machine dependence is undetermined.

The GitHub log review found no other slow test launching this PowerShell
provider fixture. The SQLite enrollment registry (14.589 s),
the SQLite Team-close receipt test (11.683 s), and the reader-retirement
CLI test (11.451 s) use different fixtures. The reader-retirement test
launches Azami and waits for reader renewal, with its own 15-second wait.

The tracked [samples](windows-provider-fixture-samples.tsv) have SHA-256
`d4af477dc25c18c9e4a8670d06ef1e3ae5409c69eaeb81c53f06028baaad80a6`.
The original run journal and per-process outputs are retained by the
maintainers. The journal has SHA-256
`1598cda88ab7186019800266e05ace07afa2648dafc5c76dde1ab3a4e3311475`.
The instrumented baseline executable has SHA-256
`ef8f35a209ea1d3b51a1b02d6fbad399788acb2b891f652b0ad05e80cec7f15d`.
The instrumented candidate executable has SHA-256
`27a90f000d07b79e17c2321e5fb262dd3406905b6eefef06210125821ed0905a`.
The disposable Windows checkout and binaries were removed after preserving
the logs and confirming that no experiment processes remained.

## Decision

Use the test binary for the fixture provider and its descendant. The test
still checks approval cancellation, the exact interrupt destination, and
exit of both processes. Keep the existing deadlines and shutdown wait.

## Revisit conditions

If the test times out again on a hosted runner, collect the same phase
timestamps there and compare approval startup, interaction, and job
reaping separately.
