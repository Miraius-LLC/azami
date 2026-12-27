# Proposal

## Why

A newly seated agent receives a Task before it knows Azami's workflow. The delivery must explain the next action without requiring prior training, a preinstalled skill, or knowledge of receipt hooks.

## What Changes

- Stage 1: add concise, localized Task delivery guidance for checking scope, no manual receipt operation, stdin result reports, progress, and blockers; preserve the original request and delivery envelope.
- Stage 2: use the agent section at the end of top-level help and the Task guidance in detailed help.
- Stage 3: integrate the local, display-only `azami skills read` action and canonical role assets owned by install-agent-skills. Advertise it only in binaries that implement it.
- Keep the delivered guidance concise and leave the guarded stdin example in the Member skill and getting-started guide. Use fresh-agent checks for changed guidance and representative Codex and Claude Code checks before release.

## Capabilities

### New Capabilities

- `agent-guidance`: progressive, version-matched entry guidance from delivered Tasks through help to a local agent guide. Delivery transport and receipt evidence remain owned by `message-delivery`; command organization remains owned by `formation-cli`.

### Modified Capabilities

None. The existing delivery context and envelope contract remains intact; the new capability adds guidance within that context.

## Impact

- Uses the integrated [Task naming](../archive/2026-12-15-rename-assignment-to-task/proposal.md), [object-first CLI](../archive/2026-12-24-rename-run-to-team/proposal.md), and Member identity discovery. The report command uses `task write TASK` with explicit Team context.
- Expected implementation owners: Worker delivery rendering and locales, CLI clap/help and guide rendering, focused presentation tests, and the agent integration documentation.
- Complements [add-message-delivery](../archive/2026-12-27-add-message-delivery/proposal.md), [localize-formation-workflow](../archive/2026-12-28-localize-formation-workflow/proposal.md), and [discover-member-identity](../archive/2026-12-24-discover-member-identity/proposal.md). Member discovery must be available before it is advertised.
- No protocol, ledger, credential, receipt, original request, or error contract changes. Skill installation, provider setup, and MCP registration remain separate planned work.
- The delivered instructions work independently. Stage 1 already ships help and the role display command together.
