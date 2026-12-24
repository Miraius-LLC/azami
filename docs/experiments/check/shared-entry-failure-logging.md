+++
date = "2026-12-21"
topic = "check"
trial_kind = "wall"
title = "Keep shared-entry fixture logs on failure"
status = "Adopted"
reason = "The candidate exposed child logs during panic and kept successful tests quiet. Both focused timing changes were within baseline variation."
+++

# Keep shared-entry fixture logs on failure

The Linux x86-64 comparison used `8f94bcd3` and `308ccbdb` on a shared
32-logical-CPU host with Rust 1.100.1, nextest 0.9.154 and test files on
tmpfs. In `apps/azami/tests/shared_entry_compat.rs`, run
`message_reads_and_lookup_use_shared_entry` and
`joined_worker_and_server_deliver_to_native_claude_and_codex` together
with the default-parallel `ci` profile. Five invocations per arm used the
first as a warm-up. Admissions were separate and host load differed.

All ten invocations passed. The four-sample warm medians were 1.148 →
1.054 s for Message lookup and 7.387 → 7.381 s for native delivery.
Baseline spreads were 0.269 and 0.121 s. The candidate compatibility
suite passed 72 tests, skipped 16 and exited 0. Its subprocess check
observed identical child markers on panic and silent success. A kill
without unwinding cannot print the logs through the fixture callback.

**Decision.** Keep failure capture. The timing does not establish a
speedup or explain the [original parallel failures](../server/historical-recovery-and-concurrency.md#shared-entry-parallel-failures).
Repeat under matched load if either test slows by over 0.10 s and more
than the observed baseline spread.

The original baseline and candidate log digests are
`ff3ea0396c28a0f1a974aacb1901195f1463bdf31989e717d0614886f406db09`
and `7f2881fb1cbb1d208e7b12cf2154590245c4dbb82c4d82ec9d24f27a741d1116`.
The maintainers can locate the restricted logs by these digests.
