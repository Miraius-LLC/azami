+++
[[trials]]
date = "2026-12-16"
topic = "cli"
trial_kind = "latency"
title = "Use shared Formation entry for seated lists"
status = "In progress"
reason = "Compare the three seated list forms with the existing credential exchange on the same fixture."
anchor = "preregistration"
+++

# Shared Formation entry for seated lists

## Preregistration

Compare seated `team list`, `member list --team run:entry-compat`, and
`pane list` in JSON mode before and after moving them to shared entry.
The primary measures are successful connections and application RPCs
including negotiation. Require one connection and two RPCs per candidate
invocation with the same JSON result and actor shape. Compare against
the same three forms in the [command census](all-commands-census.md),
which used three connections and seven RPCs for each on a larger
fixture. Its timing is contextual because the history sizes differ.

Use release builds at the pre-change integration point `d8565fec` and
the implementation candidate. Run both on the existing isolated CLI
fixture with its synthetic pane inventory, matching Worker and Server,
fresh PostgreSQL database per side, and one observed coordinator on a
two-seat Team. Warm the services and start a new CLI process each time.
Use loopback, one sample at a time, and the shared resource queue.
Record the build revisions and binary digests, toolchain, platform,
CPU count and competing load. Preserve the raw sample records and
normalized output checks. Normalize the generated Node ID for the single Worker only. The
one-Team comparison expects an empty continuation cursor.

For each command take one warm-up pair, two A/A pairs, and five A/B
pairs, alternating side order across pairs. Stop on output, authorization,
or count discrepancy and keep failed samples. Bound timed sampling to
five minutes after fixture setup. Report median wall time and median
paired saving as descriptive results. Claim an improvement beyond the
local control only if the median saving exceeds the maximum absolute A/A
difference. Adopt on connection and RPC counts and behavioral parity
regardless of timing.
