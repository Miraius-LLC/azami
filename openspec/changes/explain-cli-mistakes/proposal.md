# Proposal

## Why

A survey of 15 invocations in Japanese, English and JSON (45 executions) found that discarded clap details leave agents unable to repair their arguments. Authentication failures also omit safe, actionable recovery information.

## What Changes

- Explain missing arguments, unknown options or commands, and invalid value shapes with safe argument identification, clap-provided canonical suggestions and command-specific help.
- Explain equals syntax for values beginning with a hyphen without repeating supplied values.
- Add static `azami member current` guidance for Member binding rejections without revealing whether a Run exists or belongs to another Member.
- Distinguish missing local credentials from credentials rejected by the server.
- Put specific help or `azami member current` first in next_commands.
- Add minimal structured JSON cause and argument information while retaining existing fields, public codes, exit statuses and retry safety. Terminal guidance is localized; JSON remains English.

## Capabilities

### New Capabilities

None independently introduced.

### Modified Capabilities

- `cli-failures`: Add safe repair diagnostics to the capability introduced by the pending `define-cli-failures` change. Integrate/archive that base before this additive delta; do not create a parallel capability.

## Impact

CLI parsing, typed failure presentation, English/Japanese locales and local credential provenance; focused CLI tests and documentation. No server, protocol, communication or generated-binding changes.

`rename-assignment-to-task` and `organize-cli-by-noun` land first. All examples use the resulting command tree, including `azami run status`, `azami task reports` and `azami report --task`. Static identity hints require `discover-member-identity` to provide `azami member current`.

This change owns diagnostic content and scoped Member-rejection guidance. Identity owns seat discovery and its static Operator hint. Its scoped exceptions now assign this diagnostic work to this change; preserve that ownership during integration. No implementation, aliases, authority changes or automatic retries are proposed here.
