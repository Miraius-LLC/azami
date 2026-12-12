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

See [Remove duplicate deadline waits from locale checks](../check/worker-deadline-test-wait.md)
for the separate timing comparison and its retained samples.
