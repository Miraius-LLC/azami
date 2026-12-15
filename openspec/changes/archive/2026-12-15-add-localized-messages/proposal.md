# Proposal

## Why

Azami users need to read command output and choose Formation actions in
English or Japanese. A shared server must support users of both languages
while keeping the data consumed by scripts and tools stable.

## What Changes

- Add English and Japanese messages for the CLI, including command help,
  option descriptions, and diagnostics. Keep the shared Fluent catalog
  available for later presentation surfaces.
- Resolve each user's display language on the client. Keep the repository's
  communication and artifact language policies in shared configuration,
  with repository overrides defined in its key registry.
- Put generic message keys, named values, locale selection, and rendering
  in the public `azami-i18n` package. Keep product wording and delivery
  behavior in the consuming adapters.
- Keep the Worker catalog available and verify guidance rendering in
  fixtures. Preserve the shared client's failure classification across
  presentation languages and keep JSON diagnostics and logs in English.
- Track picker coverage, server interpolation values, and recorded
  guidance delivery in [localize Formation workflow](../localize-formation-workflow/proposal.md).

## Capabilities

### New Capabilities

- `localized-messages` provides client-side language selection and rendering
  for human-readable Azami messages.

## Impact

The shared catalog and language lookup serve the CLI and the Worker's
catalog fixtures. The failure classification, retry safety, next
commands, and exit statuses retain their existing meanings. The shared
configuration change provides the `azami-config` display preference API
and keeps repository communication and artifact policies separate.
