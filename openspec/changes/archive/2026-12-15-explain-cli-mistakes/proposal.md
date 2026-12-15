# Proposal

## Why

A survey of 15 invocations in Japanese, English and JSON (45 executions) found that discarded clap details leave agents unable to repair their arguments. Authentication failures also omit safe, actionable recovery information.

## What Changes

- Explain missing arguments, unknown options or commands, and invalid value shapes with safe argument identification, clap-provided canonical suggestions and command-specific help.
- Explain equals syntax for values beginning with a hyphen without repeating supplied values.
- Explain Member binding rejection without revealing whether a Run exists or belongs to another Member. Retain available Worker help until identity discovery ships.
- Distinguish missing local credentials from credentials rejected by the server.
- Identify rejected standard-input Operator tokens in Worker pairing and explain when the input was a secret reference. Explain absent local seats on Member reads and offer explicit Operator forms where supported.
- Put command-specific parser help first in next_commands; never advertise an unavailable command.
- Add minimal structured JSON cause and argument information while retaining existing fields, public codes, exit statuses and retry safety. Terminal guidance is localized; JSON remains English.

## Capabilities

### New Capabilities

None independently introduced.

### Modified Capabilities

- `cli-failures`: Add safe repair diagnostics to the capability introduced by the pending `define-cli-failures` change. Integrate/archive that base before this additive delta; do not create a parallel capability.

## Impact

CLI parsing, typed failure presentation, English/Japanese locales and local credential provenance; focused CLI tests and documentation. The shared client preserves remote authentication rejection as a typed cause; no server, protocol, communication behavior or generated-binding changes.

Implement against the available command tree before the naming and identity changes.
Command-specific repair text derives names from clap metadata in one diagnostic
module. Later naming changes update those definitions rather than localized prose.
`member current` is unavailable in this version and must not be advertised.

This change owns diagnostic content and scoped Member-rejection guidance. Identity owns seat discovery and its static Operator hint. Its scoped exceptions now assign this diagnostic work to this change; preserve that ownership during integration. No implementation, aliases, authority changes or automatic retries are proposed here.
