# Proposal

## Why

Replacing an installed binary leaves the Worker running its previous build, while hooks can retain a version-specific executable path. Repeating installation should converge these local integrations without losing saved settings or interrupting delivery, before any automatic release acquisition is introduced.

## What Changes

- **Stage 1 — installation convergence.** Preserve the owned Worker configuration and report the existing state on repeated installation. Keep same-build installs idempotent, converge verifiably owned hook entries through a stable executable entry where available, and keep explicit skill installation under its existing ownership and revision rules.
- **Stage 2 — Worker activation.** Pause admission, finish accepted work, keep the existing hook listener receiving and saving receipts while the delivery child is replaced, and verify the new child. Resume only a stop attributable to an unfinished activation. Report deliberately stopped or unexplained stopped services and guide the operator to explicit restart.
- Separate package acquisition from activation: Homebrew continues to own Homebrew binaries. Add no `update` command, downloader, server updater, or implicit installation of other integrations.
- Require acceptance of delivered commands, hooks, and reports on the deployment combinations supported by the release before enabling automatic updates. Under [ADR 0013](../../../docs/adr/0013-fresh-ledger-release-cutover.md), use matching v0.0.3 deployments. Use first-stage vocabulary (`team`, `task write`) in new guidance and candidate fixtures.

## Capabilities

### New Capabilities

- `installation-convergence`: Repeatable local installation with preserved configuration, safe Worker activation, and owned hook convergence.

### Modified Capabilities

- `release-distribution`: Gate automatic updates on executable deployment and activation acceptance.

## Impact

The future implementation affects the CLI hook installer, application service adapters, Worker local control and delivery admission, build identity records, service documentation, and release acceptance fixtures. Stage 2 needs a negotiated Worker transport barrier to prove the retiring generation has no unrecoverable offers. It reuses existing Ledger events. Current hook ownership, routing conflicts, and repair are covered by the installation acceptance. Stage 1 follows the in-flight `autostart-services` repeat-registration behavior. Stage 2 adds a qualified transition for a changed executable. The existing user service will host the persistent receipt listener and the replaceable delivery child. The service host and its bootstrap are outside automatic replacement. Receipt continuity and interrupted activation tests must pass together before activation ships. This proposal contains no implementation or automatic-update enablement.
