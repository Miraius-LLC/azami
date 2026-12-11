+++
date = "2026-12-12"
area = "Checks"
title = "Separate Worker transport tests"
status = "Adopted"
experiment = "Move Worker connection and Server workers tests into sibling module files. Compare Nextest inventories and test bodies."
result = "All 138 test names, binary IDs, and ignore flags match across seven test binaries. Two tests remain ignored. Build-time effect of the move was not measured."
reason = "The shorter production files preserve the existing test binaries, module paths, and coverage."
+++

## Coverage

The inventories compared base `6f3a6b49` and candidate `aa3b9c50` on
Apple Silicon. For each revision, run:

```sh
mise exec -- cargo nextest list --locked -p azami-server -p azami-worker \
  --ignore-default-filter --message-format json |
  jq -c '."rust-suites"[] | ."binary-id" as $id | .testcases | to_entries[]
    | [$id, .key, .value.ignored]' |
  LC_ALL=C sort > inventory.jsonl
```

The sorted inventories were byte-identical (SHA-256
`1916e23a96f29e1bb9106a225c5fd8adb55ff9413b0fbe01fff208caaba2263b`).
The moved test bodies matched after removing module indentation and
formatting both copies with rustfmt.

## Related deadline test change

The candidate runs each real deadline scenario once and checks English
and Japanese rendering without a socket wait. The same two CLI smoke
tests passed in all three sequential samples per revision. These are
Nextest execution times on an Apple M5 Pro with macOS 27.2.1, Rust
1.100.1, and Nextest 0.9.152. Both revisions ran with one test thread
in the default test profile. Compilation is outside the samples.

| Test | Base samples (s) | Candidate samples (s) |
| --- | --- | --- |
| Report retry diagnostic | 1.590, 1.595, 1.596 | 0.544, 0.547, 0.546 |
| Worker connection and Member reporting | 12.268, 12.278, 12.261 | 9.786, 9.940, 9.982 |
| Combined Nextest execution | 13.859, 13.874, 13.857 | 10.331, 10.488, 10.528 |

The combined median fell by 3.371 seconds. Each cohort ran as a block
and the repeated baseline samples spanned 0.017 seconds. The comparison
covers these two tests and includes the effect of removing their four
duplicate waits.

```sh
mise exec -- cargo nextest run --locked -p azami --test cli_smoke \
  -E 'test(=report_retry_diagnostic_requires_the_original_stdin) | test(=worker_connection::coordinator_assigns_and_assignee_reads_and_reports_from_verified_panes)' \
  --test-threads=1
```
