# Proposal

## Why

Daily use of development builds needs an opt-in release-candidate checkpoint before stable publication. Candidates must be identifiable and recoverable without reaching users of stable distribution channels.

## What Changes

- Publish numbered `0.0.3-rc.1` candidates as GitHub prereleases; keep stable channels unchanged.
- Extend the mandatory publication guard to stable or numbered RC tags while retaining dev rejection and committed manifest/lock equality.
- Retain archive-only installation and local builds from the exact candidate commit (no RC image publication); do not add an RC Homebrew formula or shell installer.
- Define daily-use evidence, promotion criteria, per-candidate upgrade/rollback classification and partial-publication recovery.
- Add a TODO completion item. This change does not implement or publish anything.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `release-distribution`: Opt-in candidate channels, promotion evidence and recovery policy.
- `release-tag-version`: Extend tag equality checks to numbered RCs without widening stable-only comparisons.

## Impact

Release guard/parser tests, dist configuration/generated workflow, release resolver integration, server image workflows, release documentation and records. Depends on identify-prerelease-builds for dev identity and the pre-publication guard. No new Ledger format or migration is introduced here. Compatibility depends on the candidate's included changes, not its suffix. Apply release workflow changes after the development build identity and publication guard changes land.
