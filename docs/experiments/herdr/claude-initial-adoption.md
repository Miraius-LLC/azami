+++
date = "2026-12-25"
topic = "herdr"
trial_kind = "latency"
title = "Compare real Claude startup adoption with early Herdr reconciliation"
status = "Declined"
reason = "The 20 baseline Claude launches had no five-second-scale adoption waits, and all ten stock Codex first inputs produced an ID-bearing notice across the two releases."
revisit_when = "Repeat the comparison when a real Claude ID is observed missing after detection and verify Worker adoption on both revisions."
+++

# Real Claude startup adoption with early Herdr reconciliation

## Preregistration

Compare baseline `801970acda5fa382c58713b6538ffdac1540fbf1` and
candidate `81fe936295f5dcdb1412338f280bc54ccf466232`. Determine
how often a real, idle Claude window takes at least four seconds from
Herdr agent detection to Worker adoption of the same conversation.
That threshold includes waits on the scale of the five-second quiet
reconciliation interval. Report the individual times and any window
that never yields a verified adoption.

Apply the same disposable witness to
`apps/worker/src/claude/mixed.rs:741–751` in both revisions. The
witness records the conversation fingerprint immediately after updating
the Worker's resolved-adapter map. The observed target and fingerprint
must match the isolated Herdr pane and its `agent_session` value. This
uses the Worker binding itself. It does not infer adoption from a
public pane-list readiness label.

Use an independent subscription to Herdr's lifecycle stream and
timestamp the matching `pane.agent_detected` event. Poll `pane.get`
roughly every 20 ms to bracket ID visibility. A positive readback
establishes that Herdr had the ID by the time of the response. The
last negative request provides a conservative lower bound for the
write. Both processes timestamp observations on the same host clock.
Preserve signed timing if detection is observed after adoption.

Use Claude Code 2.1.358, Herdr 0.9.5, and a serial arm64 macOS
fixture. Each launch uses a fresh World, an isolated Herdr server,
one measured pane, a local SQLite Ledger and a private Claude
profile with the official Herdr integration. The model endpoint is a
loopback fixture. Send no input or Tasks. Complete ten alternating
rounds of baseline and candidate, with one managed and one stock
launch per revision per round. Record contemporaneous host load.
End after matching adoption and a short event-drain interval, or
preserve at least eight seconds after detection if there is no match.
Preserve blocked starts and timeouts separately.

Build both disposable product checkouts with
`cargo build --locked --release -p azami --bin azami`. Build the
instrumented `c35d6bd53b54fcf929540abb8255eb10e7d93fc6` runner
with `cargo build --locked -p azami-e2e --bins` and
`cargo build --locked -p azami-plugin-herdr --example e2e`.
Run the example with `<azami-binary> idle-id-probe`,
`AZAMI_E2E_AGENTS=real`, `AZAMI_E2E_LEDGER=sqlite`,
`AZAMI_E2E_TEAM=claude-code`, and
`AZAMI_IDLE_LAUNCH=owned` or `stock`. Point
`AZAMI_TEST_CLAUDE` to the real Claude CLI and set the
Herdr executable in both `AZAMI_E2E_HOST` and `AZAMI_IDLE_HERDR`.
Enable the independent receiver with `AZAMI_HERDR_EVENT_TAP=1`.

## Conditions

An 18-core arm64 developer Mac ran macOS 27.3 (26C62), Claude Code
2.1.358, Herdr 0.9.5 and Rust 1.100.1. The one-minute load average
immediately before each sample ranged from 18.07 to 37.34. Other jobs
on the machine were active. Only one measurement ran at a time. The
fixture opened one Claude pane in a fresh Herdr instance, and no
other agent windows participated. The real Claude child used the
isolated profile and a local model endpoint. No input was sent. No
measurement ran on a different machine in this comparison.

The optimized instrumented product SHA-256 values were
`68bf133573776f2392cfc2593aa537839854a940b52c4a10d1700366d329e38d`
for the baseline and
`866c4e3117b04f2645985e68333b71522346518e2d389309be68f75f9d0fe3d9`
for the candidate. The product witness patches were identical. The
originals manifest SHA-256 is
`32e63e464f66153d814bbdf0923f2dbc9fd297ff0b16681c0874b02a6c203c33`.
The private raw logs, load samples and witness patches are available
from the maintainers by that checksum.

## Results

All 40 launches exited successfully. In every launch the first
positive Herdr read already held the Claude conversation ID while
the Herdr pane's agent field was empty. Each Worker adoption matched
the same pane and conversation. Every adoption preceded the
independent detection notification. Negative values are relative to
receipt of that notification.

| Revision | Launch | Minimum (ms) | Median (ms) | Maximum (ms) | At least 4 s |
| --- | --- | ---: | ---: | ---: | ---: |
| 801970ac | Azami | -378.537 | -363.686 | -322.024 | 0/10 |
| 801970ac | Stock | -485.950 | -417.388 | -350.030 | 0/10 |
| 81fe93629 | Azami | -476.963 | -365.994 | -352.069 | 0/10 |
| 81fe93629 | Stock | -484.539 | -455.049 | -357.898 | 0/10 |

For ten samples, nearest-rank p95 and p99 are the reported maximum.
From launch request to adoption, median times were 213.590 and
158.817 ms on the baseline and 206.688 and 113.451 ms on the candidate
for managed and stock respectively. The launch-to-adoption ranges
overlapped. Background scheduling was uncontrolled, and no arm
exercised an ID newly appearing after agent detection. The results
do not attribute a latency reduction to the candidate's bounded
reconciliation.

## Decision

Do not integrate `81fe936295f5dcdb1412338f280bc54ccf466232`. It
adds a 100 ms startup reread, bounded to one second, before quiet
reconciliation. None of the 20 baseline real-Claude launches waited
at the five-second scale. The [real Codex first-input comparison](idle-agent-session-registration.md#first-input-and-selected-target-visibility)
received an ID-bearing Herdr notification in all ten trials, even
when input arrived after the proposed fast window. The simulated
late-report case remains valid for that ordering, and these samples
did not identify a real launch that the additional product path protects.

The observed baseline five-second-scale frequency was 0/20. The
real startup sample does not establish a benefit from early
reconciliation. The substitute regression deliberately marks an
agent without a session, waits for the Worker's initial snapshot,
and then sends `pane.report_agent_session` separately. In these real
Claude launches, the official `SessionStart` hook reported the ID
before the pane's agent field was set. In the earlier substitute
timing, 420–467 ms was the wait from a successful Herdr ID read to
the reread that led to adoption. That measurement was a different
interval from detection to ID registration.

## Revisit conditions

Repeat the same two-revision comparison for real launches where a
negative Herdr read after detection proves the ID is still absent.
Keep the quiet five-second threshold and the same Worker binding
witness. Record whether the ID-bearing notification is available
before making a decision about the early reconciliation path.
