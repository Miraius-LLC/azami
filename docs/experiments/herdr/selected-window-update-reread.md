+++
date = "2026-12-27"
topic = "herdr"
trial_kind = "latency"
title = "Reread a selected window after an update"
status = "On hold"
reason = "All 12 title-triggered lookups finished within the existing budget. The steady working windows emitted no selected updates during sampling."
revisit_when = "Repeat the source-specific Worker lookup if a real working-window stream causes the two-second deadline to expire."
+++

# Selected window updates during a read

## Preregistration

Can a selected-window lookup finish within its existing two-second
budget when a real agent is working? Keep the original subscription,
discard the in-flight proof on a selected update, and require each
lookup to return the same verified conversation. If natural traffic
exhausts the budget, stop before testing an event filter.

Measure the selected window's update count in five complete one-second
intervals per agent. Run one Worker lookup in each interval. Use six
separate rename trials per agent to induce real updates during a
lookup and time the final uninterrupted read. Include all attempts
and keep the forced updates separate from the natural count.
This budget check does not estimate an A/A or A/B speed difference.

The first pass uses ordinary concurrent renames. If the trace
contains no overlapping update, hold the initial read just after its
snapshot and rename the window after that signal. Measure only the
replacement read and record total forced lookup time separately.
Start the follow-up's natural sampling after Herdr reports the
agent as working.

## Conditions

The target is `plugins/herdr/src/observation.rs:320`, reached through
the Worker's source-specific `ResolveTargets` request. The failing
control is `a3c037151` over `145834b89`. The reread candidate is
`824526265e2baf564f0538405062cba3210fb97f`.

Use an isolated SQLite World, Herdr 0.9.5, Claude Code 2.1.358, and
Codex 0.180.0 on Apple M5 Pro macOS 27.3. Build in the development
profile with rustc 1.100.1. Use one agent and one fixture at a time.
Keep the turn active using the local model's hold signal and observe
Herdr's public `pane.updated` subscription. Candidate instrumentation
times the qualification attempt and counts discarded attempts.

## Results

The fixed fixture reproduced the stale refusal on the baseline
(exit 101). The candidate passed that test and its terminal,
conversation, foreground, close, move, disconnect, and deadline
controls. The Herdr library suite passed 87 tests with one ignored.

The first trace build failed because its printed vector length needed
a type annotation. After correction, the ungated pass succeeded.
Each agent had five consecutive one-second bins with zero selected
updates. All ten natural lookups matched the conversation, with a
maximum of 4.997 ms. Herdr reported the agent as working at the end
of both intervals. Six concurrent renames per agent overlapped no
selected update and provide no reread samples.

With an already-working Claude window and a held initial snapshot,
`pane.rename` was acknowledged but produced no selected update at
the lookup before the deadline. The deliberately held call returned
empty after 2,003.147 ms. This stopped the rename cohort before Codex.
The corresponding five natural intervals still had zero notifications
and all five lookups matched. The follow-up uses a changed terminal
title, which is an update source in the
[Herdr 0.9.5 socket contract](https://github.com/herdrdev/herdr/blob/v0.9.5/docs/next/website/src/content/docs/socket-api.mdx#event-subscriptions).

The first title-control attempt completed five natural Claude lookups
but stopped before producing a title change because the headless
process-info response had no TTY path. For the final run, the fixture
identified the isolated pane shell's open terminal separately and wrote
a distinct OSC terminal title after the actual snapshot had completed.
The hold applied only to the first attempt of each controlled lookup.
The final run used one fixture at a time on the shared host
(one-minute load 26.54 at startup).

| Agent | Natural pane updates per second (five bins) | Natural lookups, range (ms) | Completed gated lookups | Final reread, range (ms) | Gated lookup max (ms) |
| --- | --- | --- | --- | --- | --- |
| Claude Code | 0, 0, 0, 0, 0 | 5/5, 1.852–2.181 | 6/6 | 1.177–1.599 | 111.699 |
| Codex | 0, 0, 0, 0, 0 | 5/5, 3.473–4.114 | 6/6 | 3.015–3.922 | 114.660 |

Herdr reported both agents working at the start and end of the final
natural intervals. All 12 control lookups had at least one selected
event. Lookups with two events discarded both attempts before
returning their proof. Claude reads restarted once in five controls and
twice in one. Codex reads restarted twice in all six controls. The
end-to-end gated values include the wait for the injected title change
to be published. The final reread values begin after the last event.

The fixture and trace patches, commands, binary digests, and full logs
are retained privately. Contact the project maintainers with the
following original log checksums for access.

| Original | SHA-256 |
| --- | --- |
| Initial trace build | `3f67b122840a4df69b7d547a800cc17d74004dfd660d73ee0fffe2e1480ffa19` |
| Ungated real run | `32a916736ec81fd528a15b62049f2545c2c181599b463ecc25c01acbe32f96da` |
| Gated rename run | `ec9b0c704d8ef0c3ed78671a447b2580e8a638e0c0536e0ee02c26aa1a234fc2` |
| First title-control setup | `5ea82cbfd3bb00cc9c24d14cdbdde3e2a0d37627e7ea4468d058eecf69ee8eb8` |
| Completed title-control run | `c0047f6c624fdabe0cca83b6546290e2701549d86ff6933275b2b7be6adc3173` |

Each completed or errored World followed the private host and Worker
shutdown path. The temporary fixture and instrumentation sources were
reverted after the runs.

## Decision

The measured lookups fit the two-second budget. The
candidate is ready for a landing decision with one subscription
and deadline per lookup. A separate identity-based event filter
has no measured need.

## Revisit conditions

Reopen the filter question if a real working window reproduces
a deadline failure during the same source-specific lookup. Record
the per-second event count and the last uninterrupted read before
attributing the failure to a stream of updates. The observed
timings apply to this host and the held-turn workload.
