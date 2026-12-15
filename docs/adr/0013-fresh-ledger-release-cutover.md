# 0013 — Fresh Ledger for the v0.0.3 cutover

## Context

The v0.0.2 design preserved stored records across supported upgrades and
allowed compatible components to run during replacement. The maintainer
decision on 2026-12-15 defers that public compatibility commitment. It
keeps a narrower exception for the development deployment that already
holds active work.

## Decision

- v0.0.3 can continue using the current development Ledger. Migration
  from a v0.0.2 Ledger carries no support commitment. Archive the v0.0.2
  Ledger and matching deployment artifacts for access or rollback.
- For each development-build replacement, declare whether the candidate can
  open the existing Ledger. Take and verify a backup before replacement.
  If reuse has been approved, preserve the stored commands, Events, and
  delivery evidence that the candidate needs. Use a separate Ledger when
  reuse is incompatible or uncertain.
- Server startup must preserve existing Ledger records. An unsupported
  Ledger must be refused with recovery guidance before migration or serving.
  Keep migration history and Event versions independent. Leave routine
  migration checks, command replay fences, and explicit protocol mismatch
  errors in place.

This policy supersedes the public compatibility and replacement assumptions
in ADRs [0003](0003-protocol-transport-and-auth.md),
[0004](0004-delivery-and-state.md), [0005](0005-storage-and-speed.md),
and [0011](0011-seated-run-authority.md) for this cutover. Their descriptions
of the earlier design and current reader, writer, and delivery fences remain
part of the historical record.

## Alternatives

An in-place upgrade would require compatibility coverage for the published
Ledger and supported combinations of binaries. Retaining an archive serves
the need to recover the prior deployment while the new release starts with
its own database. Automatically clearing an existing database would discard
work when the operator selects the wrong destination.

## Current enforcement

At the policy decision, startup validates schema and readable Event
versions. v0.0.2 and the development build share the same migration files
and generation floor. These checks can accept a v0.0.2 database when its
history satisfies them. The [cutover guide](../operations/upgrade-v0-0-3.md)
therefore requires an independently verified fresh destination. Before
compatibility cleanup removes old readers or fallback paths, establish and
verify a startup refusal that distinguishes released history from explicitly
retained development history without modifying either on refusal. Histories
with identical metadata need deployment provenance beyond the schema
generation and migration checksums.
