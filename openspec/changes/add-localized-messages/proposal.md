# Proposal

## Why

Azami users need to read command output and choose Formation actions in
English or Japanese. A shared server must support users of both languages
while keeping the data consumed by scripts and tools stable.

## What Changes

- Add English and Japanese messages for the CLI and the Herdr Formation
  picker in v0.0.2, including command help, option descriptions, and
  usage examples. Share Fluent resources with the future Topcoat Web UI.
- Resolve each user's display language on the client. Keep the repository's
  communication and artifact language policies in repository configuration.
- Put generic message keys, named values, locale selection, and rendering
  in the public `azami-i18n` package. Keep product wording and delivery
  behavior in the consuming adapters.
- Render Azami-authored Member guidance in the Worker with the communication
  language recorded at Run start. Keep the submitted Message body intact.
- Send server error codes and interpolation values to clients for rendering.
  Preserve the English machine-readable contract for error identifiers,
  JSON output, and logs.

## Capabilities

### New Capabilities

- `localized-messages` provides client-side language selection and rendering
  for human-readable Azami messages.

## Impact

The implementation affects CLI parsing and rendering, user configuration,
the Herdr Formation picker, typed Member guidance, Worker rendering, and
the server error payload. The shared catalog
also defines the integration point for a future Web UI renderer. CLI
classification, retry safety, next commands, and exit statuses retain their
existing meanings.

The `add-shared-config` change supplies the `azami-config` display
preference API and repository policy schema. Implement those interfaces
before wiring localization into client entry points.
After the ADR 0008 glossary and `add-shared-config` proposals, land this
proposal before the Worker connection, lifecycle, picker, and Message
delivery proposals. The catalog and rendering can be specified and
tested with fixtures before those consumers integrate them.
`extend-run-lifecycle` owns the Run start and end Events and actor
provenance. `connect-workers-to-server` owns Member token issuance.
`add-message-delivery` owns persisted guidance keys and named arguments
in Delivery records, envelope framing, and handoff.
