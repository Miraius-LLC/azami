+++
date = "2027-01-01"
topic = "herdr"
trial_kind = "latency"
title = "Time a renamed Herdr window until Azami lists it"
status = "On hold"
reason = "Herdr 0.9.5 publishes no event for pane.rename, so the new name waits for the five-second reconciliation (median 2,632 ms, maximum 4,834 ms)."
revisit_when = "Repeat the same trials when Herdr publishes pane.updated for an accepted pane.rename."
+++

# Herdr window rename notice gap

## Preregistration

`azami member add ROLE@NAME` was refused right after a window was renamed.
Find where the new name waits. Rename one pane ten times on an isolated
Herdr server and record every event its public subscription delivers. Then
rename a pane ten times in a complete isolated World and time each rename
until `azami pane list` shows the name. Vary the delay before each rename
so that the samples cover the reconciliation interval. Finish by adding a
Member by a name that was just set.

Fix Azami only if Herdr reports the rename and Azami is late to use it.

## Conditions

Apple M5 Pro, macOS 27.3, Herdr 0.9.5, Azami `adccc0f42` (its Server,
Worker, and Herdr plugin sources match `1a3fbd49d`). The World used SQLite
and substitute Claude Code agents. Two Worlds ran at once with five list
samples each, polling every 20 ms. Each server used a temporary home,
configuration, and socket.

## Results

The raw subscription covered 20 pane, tab, workspace, and layout event
types.

| Operation | Trials | Events |
| --- | --- | --- |
| `pane.rename`, shell pane (3 s wait) | 10 | None |
| `pane.rename`, pane with a reported agent (1.5 s wait) | 10 | None |
| Terminal title change (control) | 3 | `pane.updated` after 14–65 ms |
| `tab.rename` (control) | 2 | `tab.renamed` after 40–46 ms |

`pane.get` returned the new label after every rename. The pane `revision`
did not change.

The [0.9.5 handler](https://github.com/herdrdev/herdr/blob/v0.9.5/src/app/api/panes.rs#L1486)
stores the label and returns without emitting an event. The tab handler
emits `tab.renamed`. The preview build of 2026-12-05 has the same pane
handler, and Herdr's own rename dialog calls the same method.

| World | Rename to `pane list` (ms) | `member add` by the new name (ms) |
| --- | --- | --- |
| 1 | 4,834, 3,648, 2,632, 1,624, 601 | Refused 107 times, accepted at 5,039 |
| 2 | 4,771, 3,752, 2,632, 1,607, 634 | Refused 107 times, accepted at 5,040 |

The ten list samples have a median of 2,632 ms and a maximum of 4,834 ms.
Each is close to the time left in
[`QUIET_RECONCILIATION_INTERVAL`](../../../plugins/herdr/src/observation.rs).
Both `member add` trials started just after a reconciliation and waited for
the full interval.

The runner marked both temporary scenes as failed because they measured
time and did not call the shared Team check. The scene was reverted.

The original report described about ten seconds. These trials did not
reproduce more than one interval.

## Decision

Leave Azami unchanged. It subscribes to `pane.updated`, and Herdr does not
publish that event for a rename. The five-second reconciliation is the only
signal that carries the new name.

## Revisit conditions

Repeat the trials when Herdr publishes `pane.updated` for an accepted
`pane.rename`. The existing subscription should then list the name without
an Azami change.
