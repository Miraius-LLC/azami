# Noun command switch verification

## Candidate scope

This candidate starts at `e6d8092`. Integrate it with the Assignment-to-Task
rename, not alone. It deliberately preserves `assign`, `--assignment`, existing
IDs and JSON field names until the separate rename stage. README and docs are
owned by the documentation candidate and are not edited here.

| Previous invocation | Current invocation |
| --- | --- |
| `azami run panes` | `azami pane list` |
| `azami status --run RUN` | `azami run status --run RUN` |
| `azami server` | `azami server start` |
| `azami server --check-ready` | `azami server check-ready` |
| `azami worker` | `azami worker start` |
| `azami install hooks` | `azami hooks install` |
| `azami uninstall hooks` | `azami hooks uninstall` |

No compatibility aliases, redirects, or custom old-command recognizer were
added. Ordinary clap diagnostics and metadata-backed suggestions remain in use.
`report`, `inbox`, private `hook-receipt`, `assign` operations, Worker enrollment
operations, and `server migrate` retain their existing purposes and channels.

Server and Worker configuration paths remain available before or after their
actions. Listener overrides belong to `server start`. Server retry guidance
retains the deployment path, listener overrides and environment reference;
migration guidance uses its own action without unsupported startup options.
Generic recovery uses available configuration/help paths instead of the
unimplemented setup command or a status invocation lacking its required Run.
Error codes, retry safety and exit classifications are unchanged.

## Checks

- Parser-only tests cover new actions, removed/missing actions, global flags,
  values, `--`, unchanged agent operations and private receipts without dispatch.
- English/Japanese help is generated from clap metadata; display orders
  100 through 199 mark Advanced preparation groups. Removed top-level paths
  are absent. The temporary assign group remains until the rename.
- Pane and parser diagnostics, fixed credential recovery, typed correction
  examples and fixed startup/remediation fixtures retain parser and output
  checks. Stored IDs, command IDs and non-command output values are unchanged.
- Docker ENTRYPOINT stays `["azami", "server"]`; CMD becomes
  `["start", "--bind-address", "0.0.0.0"]`. A CMD override used to start the
  server must include `start`. Parser tests read the actual Dockerfile and
  Compose probe and check default startup, migrate, check-ready and a CMD
  override without dispatch. The workflow readiness exec uses check-ready;
  its existing startup, authenticated RPC and graceful shutdown checks remain.
- The disposable trial tool's Azami startup and readiness invocations were
  updated too; its Herdr commands are unchanged.

Initial checks exposed old test invocations, old expected diagnostic positions
and old migration command ordering. These were updated without removing the
underlying behavioral assertions. A full workspace run then passed 659 tests
with 33 skipped; a final run covers the generic recovery guidance adjustment.
The final run passed with exit 0: 659 tests passed and 33 skipped; doc tests
passed. Strict OpenSpec validation passed all 42 items; whitespace checks passed.
The generic-recovery adjustment initially exposed an old setup expectation in
a JSON fixture; updating that command string preserved its complete envelope
assertion. No failure was worked around by dropping coverage.

Docker CLI is present, but `docker info` could not connect to its daemon.
No image build, container startup, Compose execution, or GitHub workflow run was
performed. PostgreSQL service tests, other operating systems and live services
were not exercised. All executed service tests used disposable loopback fixtures.
No live server, Worker, Herdr, or user configuration was modified; no push or
push dry-run was attempted.
