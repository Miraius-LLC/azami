# Proposal

## Why

A coordinator or liaison can see several active Teams from the same Formation
and repository. A required name gives each Team an address that describes its
purpose and can be used without copying a long opaque ID.

## What Changes

- **BREAKING**: Require a positional name in `team create NAME`. Show the
  name and immutable Team ID on create, in the directory and in Team status.
- Reserve each active name within the stored Operator's scope. Resolve exact
  names or IDs through current authorization, and report ambiguous matches
  with the authorized candidate IDs.
- Add explicit, auditable `team rename TEAM --name NAME --command-id ID`.
  Keep the Team ID and all work on that Team. Release the old name on rename
  and the current name on close. Recover uncertain renames using the original
  immutable Team ID, even when the name has been reused.
- Require an explicit immutable Team ID for irreversible Team writes,
  including close, rename and abandon-input. A name can locate a Team for
  inspection before the write.
- Start v0.0.3 with a fresh ledger and matched peers. Keep Machine naming,
  Task titles, Herdr labels and messaging in their own changes.

## Capabilities

### New Capabilities

- `team-names`: Required Team names, scoped allocation and selection, and
  recorded rename and retry behavior.

### Modified Capabilities

None. The [Stage 1 Team interface](../../rename-run-to-team/design.md) remains the
baseline. Its Stage 2 table links to this change for the naming contract.

## Impact

Team creation, Team and Member selectors, the directory and status, the
CLI help and diagnostics, and the application, protocol and ledger paths
used to persist and resolve names. This design follows both
[selector review](../../../../docs/reviews/2026-12-15-team-names-selector-review.md) and the
[independent review](../../../../docs/reviews/2026-12-15-team-names-need-review.md),
with required names as the release decision.
