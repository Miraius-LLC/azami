+++
date = "2026-12-30"
topic = "server"
trial_kind = "latency"
title = "Measure the next Task offer after a cancellation"
status = "On hold"
reason = "The cancellation preceded the Task in both candidate samples, and both offers arrived within the fixture deadline. Two samples at different host loads leave the latency effect undetermined."
revisit_when = "Repeat the two SQLite CLI smoke scenarios on the same macOS host at matched load. Measure from a successful cancellation response to the next ordinary Task offer. Investigate any two-second deadline miss or a paired median increase above the A/A spread."
+++

# Next Task offer after a cancellation

Measure monotonic time from a successful `task cancel` response to the
next Task's ordinary offer in `apps/azami/tests/cli_smoke.rs:12318`.
Use the existing two-second receive deadline. Record whether the
cancellation notice arrived first and leave it unanswered while awaiting
the Task. Use locked debug builds with the same instrumentation at
`851dbe6d4b572547eee8295b5a468efa2a3f01fc` (baseline) and
`db93d7795b81876c0cd601597fcd2c49c03f2faf` (candidate).

```sh
cargo test --locked -p azami --test cli_smoke -- --nocapture --test-threads=1 \
  coordinator_creates_four_roles_while_work_is_active \
  coordinator_assigns_and_assignee_reads_and_reports_from_verified_panes
```

Run the two SQLite scenarios serially, baseline first, with one sample
per scenario and revision. Both invocations passed the two cases. The
selector also found one ignored PostgreSQL counterpart. The runner used
an Apple M5 Pro with 18 logical CPUs and macOS 27.3. The one-minute load
was 7.43 at baseline and 14.55 at candidate start. Other host activity
was unmeasured.

| Scenario | Baseline (ms) | Candidate (ms) | Notice first at baseline → candidate |
| --- | ---: | ---: | --- |
| Assign, read and report from verified panes | 16.856 | 23.819 | No → yes |
| Create four roles while work is active | 18.838 | 25.950 | No → yes |

The samples capture Worker-stream receipt in the fixture. Conversation
input latency, A/A spread and machine dependence are undetermined.
Keep the behavioral order check and defer a latency conclusion until
the comparison can use matched load.

The SHA-256 of the original baseline log is
`5e1056515b77f1c6378eb99082d66d0c3f02d62fc07a834f291ac3473e0b7db7`.
The SHA-256 of the candidate log is
`f95068c5d3497ec55e08d423bb157625b6ab8b0df3e188182c2d12f32c5fb8b3`.
