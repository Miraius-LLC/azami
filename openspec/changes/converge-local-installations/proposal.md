# Proposal

## Why

Replacing an installed binary leaves the Worker running its previous build, while hooks can retain a version-specific executable path. Repeating installation should converge these local integrations without losing saved settings or interrupting delivery, before any automatic release acquisition is introduced.

## What Changes

- Make `worker install` preserve the owned saved configuration and converge the running executable at an acknowledged safe point; identical running builds remain a no-op.
- Make `hooks install` converge owned hook entries to the current executable through a verified stable entry where available. Preserve user edits and the existing `skills install` rules.
- Separate package acquisition from activation: Homebrew continues to own Homebrew binaries. Add no `update` command, downloader, server updater, or implicit installation of other integrations.
- Require previous-stable/candidate acceptance of delivered commands, hooks, and reports before automatic updates may ship. Use first-stage vocabulary (`team`, `task write`) in new guidance and candidate fixtures.

## Capabilities

### New Capabilities

- `installation-convergence`: Repeatable local installation with preserved configuration, safe Worker activation, and owned hook convergence.

### Modified Capabilities

- `release-distribution`: Gate automatic updates on executable mixed-version acceptance.

## Impact

The future implementation affects the CLI hook installer, application service adapters, Worker local control and delivery admission, build identity records, service documentation, and release acceptance fixtures. It adds no Formation ledger event and no central server control endpoint. It refines the in-flight `autostart-services` definition of an identical installation to include the running executable identity; that change must be reconciled before archive. This proposal contains no implementation or automatic-update enablement.
