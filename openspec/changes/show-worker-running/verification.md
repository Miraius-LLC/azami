# Foreground Worker implementation verification

Verified on macOS ARM64 on 2026-12-14. Only disposable fixtures and synthetic
credentials were used. Existing running services and user configuration were
not changed. No commit or push was made. The proposal and its TODO link were
already present when implementation began and were preserved.

## Boundaries and behavior

`apps/worker` exposes value-free lifecycle events and observed variants of the
persistent-receipt and in-memory entry points. Existing callers retain no-op
observation. Connected/restored events occur only after subscription and local
receipt-node/observation initialization. Stopping comes from the existing
shutdown future before draining; errors retain their original result and
produce a terminal failure event, not a stopped-completion notice.

`apps/cli` owns fixed localized text and the bounded display state machine.
`apps/azami` supplies monotonic time and polls transport before the presentation
timer in the same task. Notice writes now use a separate cancellable future
and one replaceable pending slot, not synchronous stderr writes. On Unix, a
verified reopen of the stderr terminal has independent NONBLOCK flags; it never
takes the standard stderr lock. Only the latest recovery deadline is retained. Loss, shutdown, or terminal
failure cancels pending recovery. Optional writes are best effort.

The production gate checks stdout and stderr terminal status and JSON mode,
only inside the running Worker branch. Stdin is irrelevant. The existing
connection log sites, fields, destinations, sampled attempt counts, retry
functions, receipt drain behavior, and operation results remain unchanged.
No protocol, stored data, enrollment presentation, startup build identity,
or private-network proposal was changed. The Worker guide now explains
keep-open, retry, stability, and Ctrl+C behavior.

## Executed checks

| Check | Result |
| --- | --- |
| `mise exec -- cargo check -p azami-worker` | Exit 0. |
| `mise exec -- cargo check -p azami` | Exit 0. |
| `mise exec -- cargo test -p azami --bin azami worker_notices` | Exit 0; 5 controlled-clock tests passed. |
| `mise exec -- cargo test -p azami-worker connection::tests` | Exit 0; 28 connection/receipt/shutdown tests passed. |
| `mise exec -- cargo test -p azami --test cli_smoke worker_connection::running` | Exit 0; 2 tests passed, including the 12-case PTY matrix and enrollment/JSON failure isolation. |
| `mise exec -- cargo deny --locked --config .config/deny.toml check licenses advisories` | Exit 0; licenses and advisories passed. |
| `mise run check` | Exit 0; 580 Nextest tests passed, 29 skipped. Formatting, Clippy, boundaries, OpenSpec, and documentation checks completed. Generated protocol doctests retain 24 ignores. |
| `mise exec -- .config/openspec-ci validate --all --strict` | Exit 0; 38 items passed. Existing informational archive-order messages remain. |
| `git diff --check` and final diff review | Passed. Existing TODO/proposal ownership and unrelated command behavior preserved. |

The five Tokio tests pause time and advance it explicitly. They cover the
three-cycle English/Japanese example, 100 flapping cycles, disconnected and
connected final states without further events, loss/shutdown/failure exactly
at expiry, one-time initial-wait guidance, failed draining, and optional
write failure. Recovery is absent at 1999 ms and present at 2000 ms after
the latest initialized connection. These are functional checks, not latency
or performance measurements; no two-second wall-clock wait was used.

Connection fixtures exercise repeated initial failures, first and replacement
subscriptions, repeated attempts, nonretryable failure, initial shutdown,
outage-backoff shutdown, and successful/failed in-flight delivery draining.
The existing retained/unconfirmed-receipt test now also verifies the stopping
event. Receipt-node I/O failure is injected after first and replacement
subscriptions to verify no premature success. Catalog construction and
observation restart remain before the same notification boundary; their
bundled-catalog failure branch was inspected, not separately fault-injected.

The PTY matrix runs both languages with both output terminals, stdin redirected
while both outputs are terminals, stdout-only redirection, stderr-only
redirection, both outputs redirected, and JSON on terminal outputs. It checks
unchanged diagnostic field sets, English event/reason codes, timestamps,
power-of-two sampled attempt counts, stderr destination, stdout completion,
and the absence of origin, Node ID, and synthetic credentials from human
notices. Enrollment commands gain no lifecycle notices. Terminal JSON failure
remains English with its existing code and exit status.

Initial PTY runs exited 101 because the fixture reused a configuration directory
across cases and mistook an earlier receipt-node file for current readiness.
The cases now use distinct fixture names. The focused tests and final workspace
check passed after that correction. The failures were fixture failures, not
successful verification.

Linux PTYs, a non-Unix build/run, and PostgreSQL checks were not executed. The
in-memory entry point used by non-Unix production wiring was exercised on macOS.
Archive ordering against `connect-workers-to-server` remains outstanding.

## Dependencies

Unix production code now depends directly on `rustix` with `fs` and `termios`
features to independently reopen and verify the terminal. Its test-only `pty`
and `process` features provide safe PTYs, nonblocking capture and fixture-process
signals; `serde_json` validates captured
schema fields; Tokio's `test-util` feature drives the stopped clock. All packages
already existed in Cargo.lock; no package version changed. The license/advisory
check above satisfies ADR 0005.

## Actual captured terminal screens

These lines came from the isolated executable PTY test. Existing JSON diagnostic
records were validated separately and are omitted here to show the added text.
The fixture establishes a connection, replaces its generation, and requests
SIGTERM after the recovered diagnostic, before the two-second human recovery
interval. The same connection notices occur with redirected stdin.

English:

```text
Worker connected and running. Keep this terminal open. Press Ctrl+C to stop.
Worker connection interrupted. Waiting for a stable connection.
Stopping Worker...
```

Japanese:

```text
Worker が接続し、稼働しています。この端末を開いたままにしてください。停止するには Ctrl+C を押してください。
Worker の接続が途切れました。安定した接続を待っています。
Worker を停止しています…
```

The controlled-clock test additionally verifies these exact final lines after
three rapid cycles and two stable seconds, without another connection event:

```text
Worker connection restored and running.
Worker の接続が復旧しました。稼働中です。
```

## Blocked-output correction

A new stalled-writer regression failed before the fix: the synchronous writer
prevented transport and shutdown completion. After the fix the same completion
assertion passes with a permanently pending asynchronous sink. Notice sinks must
never block a poll; a blocked synchronous Write implementation is not an allowed
adapter. Output retries are cancellable and rate-limited to 20 ms only after
WouldBlock. Transport always polls first and state replacement cancels a pending
notice. No writer thread or join is involved. Shutdown allows at most 100 ms for
the stopping notice, then drops output; transport draining retains its existing
contract. Bytes already accepted by the terminal cannot be recalled. Partial
writes are not retried, so output under pressure may be truncated or omitted.

Eight notice tests passed, including stale-recovery cancellation with a stalled
sink and eight simulated work lanes, and a real disposable PTY filled until
WouldBlock. The PTY check confirms cancellation and unchanged flags on the
original terminal descriptor. These are bounded functional rejection/recovery
checks, not performance claims or an eight-agent delivery load trial. The existing
two PTY/JSON/enrollment integration tests also passed. Earlier asynchronous-test
failures were corrected by explicitly yielding to the separate output future;
no transport or lifecycle assertion was removed.

Optional notices are disabled if the terminal cannot be independently reopened
and verified, or on non-Unix systems without this adapter. No blocking fallback
is used. Linux was not exercised here; macOS ARM64 was exercised.

Existing diagnostic output can still block: connection events synchronously lock
and write stderr in apps/worker/src/connection.rs, as do receipt/drain diagnostics.
This correction deliberately does not change those log paths. Consequently it
isolates the added prose, not all existing Worker output under terminal pressure.

Final correction verification: `mise run check` exited 0 (583 Nextest passes,
29 skips; OpenSpec strict 38 passes, Clippy/formatting/doc tests passed).
`cargo deny --locked --config .config/deny.toml check licenses advisories` and
`git diff --check` exited 0. No push (including dry-run), commit, real provider
configuration change, or manipulation of existing services was performed.

## Accepted terminal backpressure trade-off

The coordinator accepted truncated optional terminal notices without adding a
shared output mechanism. The review reproduced a 160-byte PTY write accepting
only 64 bytes, followed by a diagnostic on the same visual line. Diagnostic
content is not discarded by the notice path. Nonterminal and JSON invocations
suppress notices, so their machine-readable framing is unchanged. Existing
synchronous diagnostic I/O remains a separate TODO with explicit completion
criteria. The unused synchronous stalled-writer fixture and its release channel
were removed; the permanently pending asynchronous sink and shutdown assertion
remain.

## Integration with d383211

The merge retains foreground notices alongside the incoming pane-readiness,
identity-discovery, pairing-interruption and build-identity implementations.
The first combined workspace run exited 1 because the foreground PTY fixture
assumed every JSON log was a connection event. The fixture now validates one
startup build-identity record separately (including role, PID, build metadata,
field set and ordering), then retains all connection, terminal-gate and JSON
assertions. No production startup record or feature test was removed.

`git diff d383211 --check` passed for this feature's integration delta. A check
of the entire merge relative to its first parent also reports pre-existing
trailing whitespace imported in the Formation verification record and the
v0.0.2 capture patch; the historical fixture was preserved unchanged.

The feature was committed as `fe2328e`; merge commit `316c6f3` has parents
`fe2328e` and `d383211`. On that committed merge, `mise run check` exited 0:
637 Nextest tests passed, 32 skipped; strict OpenSpec validation passed all 42
items; formatting, Clippy, dependency boundaries and documentation checks passed.
The merged PTY integration tests also passed independently (2 tests). The
pre-merge notice tests passed (8 tests), and strict OpenSpec passed 38 items
before importing the additional changes. No test was removed to resolve the
merge. Separate PostgreSQL service checks, Linux execution, and real Herdr/tmux
sessions were not run. All runtime fixtures were disposable. No push, including
dry-run, or change to an existing service or user configuration was performed.

## Integration with seated Member inventory

Reviewed the connection-display delta `d383211..2a1dea2` before merging
`8acf8f2` from worktree-seated-run-impl. No blocking correction was identified.
The accepted terminal-only partial-write trade-off remains: optional prose
can be truncated, while JSON/nonterminal invocations suppress it. Existing
synchronous diagnostics remain outside the new notice path.

The merge completed without conflicts and retains both lifecycle notices and
the capability-gated Member inventory API and its authorization tests.
The agent integration guide and ADR 0011 now explicitly say to treat window
names as visible to everyone in the deployment, exclude secrets and private
work names, and expect no automatic hiding or redaction.

Merged `mise run check` exited 0: 639 Nextest tests passed, 33 skipped;
formatting, Clippy, protocol binding regeneration comparison and doc tests
passed. PostgreSQL/default-ignored checks, Linux execution, and live
server/Worker/Herdr operation were not exercised. No existing service or user
configuration was changed; no push, including dry-run, was performed.
