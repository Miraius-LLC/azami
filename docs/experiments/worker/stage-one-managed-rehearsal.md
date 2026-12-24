# Single-process Worker conversion rehearsal

## Preregistration

Exercise the development-build replacement procedure from the candidate
revision below with open Codex and Claude Code conversations. Verify the old Worker has a
delivery child and the new Worker runs in one process. After the executable
is replaced, the old build must remain in `running_build` until
`azami worker restart`. Require the new build, unchanged seats, and fresh
observations before sending the post-start probe.

Use two disposable Teams with one seated coordinator each. Send a separate
Operator broadcast during the Worker outage and after the new Worker is
ready. Require two recipient records immediately for each broadcast and one
full copy of each body in each original conversation. Observe the
`notLoaded` response on a separate Codex App Server, the Worker's socket
route, and the original TUI rollout. Match Claude's prompt journal to the
original session.

Send a third body while the split Worker is running. Wait for it to enter the
Codex rollout. During restart, forward its exact prompt, session, and turn
through the installed hook entry point. Hold the candidate behind a FIFO
until the hook exhausts its 900 ms budget. Follow the same Delivery reference
after startup. Count the original input and all enqueue attempts for that
reference. Record the state and whether any reinput occurred.

This is a correctness rehearsal with an injected outage. Hook wall time
includes subprocess overhead. A/A and A/B performance comparisons are
outside this rehearsal. The candidate revision also records a matched
[historical startup RSS comparison](historical-worker-memory-and-replacement.md#single-process-startup-footprint).

## Conditions

Run on macOS 27.3, Apple Silicon, 18 logical CPUs, with a local SQLite
Ledger, a disposable HOME and agent profiles, and a separate loopback model.
The fixture publishes Herdr observation frames for the original Codex
process and uses the ordinary terminal discovery path for Claude. Both
windows run real agent binaries and stay open across the replacement.

Build the split and single-process binaries from
`d93b459bdd292f851dc2646126ead72be57f3f6e` and
`c74422fbe44a08b823bba4aa27682f9c495c3648` using Rust 1.100.1
in the development profile. In each fixture build, change the LaunchAgent
label to the same unique disposable label. The fixture runs the actual
`worker install`, `worker status` and `worker restart` commands against
that service. The executable at the saved entry waits at the startup gate
during the outage and then executes the single-process build. The test
Server runs the candidate build throughout.

Use Codex CLI 0.179.0 with `--no-daemon` in its original terminal and a
second instance of its App Server under the same disposable Codex profile.
Use Claude Code 2.1.353. Allow the separate App Server to use its own unique
protected socket and lock. The sandbox permits Unix socket and loopback
model traffic. The fixture leaves the regular Worker registration, agent
profiles and Server alone.

Fixtures and binaries are identified by SHA-256:

- Split fixture binary `acb9ff0f73e688100ce1538e0c6240f1794efcddf3559b737a00b71cf56774bb`
- Single-process fixture binary `5a4b7dbbe53c54e83016c47113b8b4774d9ec8f2b1b224aa7510d444940c3468`

## Results

The full rehearsal completed once. The earlier attempts did not complete
the full sequence. One stopped at the fixture's temporary path spelling,
one at an unsupported per-Team Operator write, one before the old child
was ready, one while parsing the probe reference, and one while querying
the reference with a piped input. That last attempt still recorded all
four expected post-restart native inputs.

| Check | Observation |
| --- | --- |
| Service replacement | A split host and one delivery child before restart. The selected build changed first. After restart, the new PID reported the candidate in `running_build` and had no delivery child. |
| Pane observations | The two seats were identical before and after restart. The Operator Team view reported `current` and a new `received_at` for each seat. |
| Broadcast sent while Worker was stopped | Two recipient records while the receipt endpoint was absent. The original Codex rollout and Claude prompt journal each contained the full body once after startup. |
| Broadcast sent after startup | Two recipient records. The same original Codex rollout and Claude prompt journal each contained the separate full body once. |
| Codex transport | Separate App Server `thread/read` returned `notLoaded`. The Worker used `daemon_socket` with `notLoaded` for both broadcasts. The original TUI's rollout contained both complete bodies. |
| Receipt timeout and recovery | The accepted probe's hook logged a connection timeout before sending after 910 ms of wall time. Its short reference was `c9d56243`. The row was `waiting` with `codex_queued` before restart, `waiting` with input uncertainty during recovery, then `handed_off` with uncertainty cleared. The start Receipt remained absent. |
| Reinput after the missed Receipt | The same reference had one enqueue attempt across both Worker logs and one user input in the original Codex rollout. There were zero reinputs. |

The [sample journal](stage-one-managed-rehearsal.jsonl) has SHA-256
`9f7ba66aa5291c393364318b59a219249deeba709821256cc110f2f6b079c2d0`.
The full harness and run log are retained in the local rehearsal artifacts.
Their SHA-256 digests are
`8cbc0f421edbf25a5d579b6d2d248103e1f8a2aef76552120ede9c25e265c44f`
and `f71ec42bd4674445022a5108afe50266cd77a04000275d765044bd770427f23d`.
After shutdown, the disposable service label, Worker processes, and shared
App Server socket were absent.

## Decision

The candidate passed the macOS rehearsal for the split-to-single process
transition, including the previously untested real shared App Server route.
The regular environment remains pending its deployment decision.

## Revisit conditions

Repeat the same managed restart, two broadcasts, and accepted-input Receipt
timeout when changing Worker startup, Codex routing, or restart recovery.
This result covers a disposable macOS LaunchAgent and a SQLite Ledger.
