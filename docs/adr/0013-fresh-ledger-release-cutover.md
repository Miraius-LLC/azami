# 0013 — Fresh Ledger for the v0.0.3 cutover

## Context

The v0.0.2 design preserved stored records across supported upgrades and
allowed compatible components to run during replacement. The maintainer
decision on 2026-12-15 defers that public compatibility commitment while
allowing the current development Ledger to continue under the startup rule.

## Decision

- Server startup and explicit migration initialize an empty database. Open
  an existing Ledger when its Azami migration versions and checksums match.
  Otherwise, refuse before applying migrations and explain why. SQLite
  still performs its normal journal recovery.
- Migration from a v0.0.2 Ledger is outside the release commitment.
  Start with a new Ledger when upgrading from v0.0.2. Archive its old
  Ledger and matching deployment artifacts for access or rollback. Start
  v0.0.3 with matching Server, Worker, and CLI builds. Verify the cutover
  destination separately, since identical migration histories can pass
  startup checks.
- Take and verify a backup before replacing a development deployment.
  Keep migration history and Event versions independent. Preserve command
  replay fences and explicit protocol mismatch errors.

This policy supersedes the public compatibility and replacement assumptions
in ADRs [0003](0003-protocol-transport-and-auth.md),
[0004](0004-delivery-and-state.md), [0005](0005-storage-and-speed.md),
and [0011](0011-seated-run-authority.md) for this cutover. Their descriptions
of the earlier design and current reader, writer, and delivery fences remain
part of the historical record.

### Baselines at the cutover

Mainline integration and daily deployment are separate decisions. Mainline
uses the frozen PostgreSQL `0016_v003_baseline` and SQLite
`0020_v003_baseline`, followed by the frozen legacy authentication retirement.
The Server continues to require a matching SQLx history. A deployment with
the earlier retained migration chain stays on its matching build until a
separate cutover to a new Ledger is approved.

| Schema change | PostgreSQL | SQLite |
| --- | --- | --- |
| v0.0.3 baseline | 0016 | 0020 |
| Retire legacy authentication | 0017 | 0021 |
| Direct delivery and current seat projection | 0018 | 0022 |
| Window identity | 0019 | 0023 |
| Direct delivery evidence | 0020 | 0024 |
| Direct Report delivery | 0021 | 0025 |
| Pending window loss notices | 0022 | 0026 |

The baseline, authentication retirement, and new projections initialize
together in an empty database. An existing matching prefix requires
explicit migration before retiring authentication, reconstructing current
seats, or changing the direct delivery table for Reports. The reader and
writer agreement for Event versions applies independently of those schema
steps.

Obtain maintainer approval before replacing the development Ledger and
keep the original build, effective configuration, and verified backup
together for rollback. A replacement can activate Event versions that the
original build cannot read, even when the migration history matches.
Restore the pre-replacement backup before restarting that build.

## Alternatives

An in-place upgrade would require compatibility coverage for the published
Ledger and supported combinations of binaries. Retaining an archive serves
the need to recover the prior release's records after starting a new Ledger.
Automatically clearing an existing database would discard work when the
operator selects the wrong destination.

See the [cutover guide](../operations/upgrade-v0-0-3.md) for the fresh Ledger
procedure for v0.0.2 deployments.
