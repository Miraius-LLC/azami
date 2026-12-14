# Proposal

## Why

A newly seated agent receives a Task before it knows Azami's workflow. The delivery must explain the next action without requiring prior training, a preinstalled skill, or knowledge of receipt hooks.

## What Changes

- Stage 1: add concise, localized Task delivery guidance for checking scope, no manual receipt operation, stdin result reports, progress, and blockers; preserve the original request and delivery envelope.
- Stage 2: add an agent section at the end of top-level help, usable without stage 3.
- Stage 3: integrate the local, display-only `azami skills show` action and canonical role assets owned by install-agent-skills. Advertise it only in binaries that implement it.
- Set presentation budgets, guard against submitting example text, and use one fresh-agent set for a changed stage plus representative Codex and Claude Code checks before release.

## Capabilities

### New Capabilities

- `agent-guidance`: progressive, version-matched entry guidance from delivered Tasks through help to a local agent guide. Delivery transport and receipt evidence remain owned by `message-delivery`; command organization remains owned by `formation-cli`.

### Modified Capabilities

None. The existing delivery context and envelope contract remains intact; the new capability adds guidance within that context.

## Impact

- Requires [rename-assignment-to-task](../rename-assignment-to-task/proposal.md) and [organize-cli-by-noun](../organize-cli-by-noun/proposal.md) first. Examples use `--task`, `task`, `run status`, and `member current`; this change does not implement those names or identity resolution.
- Expected implementation owners: Worker delivery rendering and locales, CLI clap/help and guide rendering, focused presentation tests, and the agent integration documentation.
- Complements [add-message-delivery](../add-message-delivery/proposal.md), [localize-formation-workflow](../localize-formation-workflow/proposal.md), and [discover-member-identity](../discover-member-identity/proposal.md). Member discovery must be available before it is advertised.
- No protocol, ledger, credential, receipt, original request, or error contract changes. Skill installation, provider setup, and MCP registration remain separate planned work.
- Each stage is independently releasable after the naming prerequisites; stages 2 and 3 do not gate stage 1.
