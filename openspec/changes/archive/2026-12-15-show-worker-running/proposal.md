# Show that a foreground Worker is running

## Why

An enrolled `azami worker` opens its first connection without telling the person
at the terminal that it succeeded or that the process must stay open. Existing
recovery diagnostics describe transport events but do not explain what to do.

## What Changes

- Add concise English and Japanese foreground notices for connection, loss,
  recovery, and shutdown initiation, using existing language selection.
- Show keep-open/Ctrl+C guidance once per process. Coalesce repeated connection
  interruptions until a locally initialized connection stays up for two seconds;
  leave diagnostic logging and reconnect timing unchanged.
- Keep a short stopping notice to distinguish shutdown draining from running;
  omit a separate stopped confirmation in this first version.
- Show notices only for the running Worker with terminal stdout and stderr,
  outside JSON mode; preserve redirected, unattended, and structured output.
- Retain all existing diagnostic events, fields, destinations, and sampling.
  Show no credentials, pairing input, origin, address, or Node identifiers in
  the new notices.
- Link the existing TODO item to this single presentation change.

## Capabilities

### Modified Capabilities

- `worker-connection`: Add terminal lifecycle presentation requirements to the
  capability established by `connect-workers-to-server`, without replacing its
  enrollment, recovery, or diagnostic requirements.

## Impact

Implementation will affect lifecycle notification wiring in `apps/worker`,
terminal rendering in `apps/cli` wired by `apps/azami`, CLI language catalogs,
focused tests, and the running-Worker section of the getting-started guide.
No protocol, credential, configuration, storage, or retry-policy change is needed.

[identify-prerelease-builds](../2026-12-27-identify-prerelease-builds/proposal.md) owns
startup build-identity logs. [clarify-worker-pairing](../2026-12-15-clarify-worker-pairing/proposal.md)
owns pairing/join input and output. Neither is part of this change. Automatic
service installation and a persistent status dashboard remain separate work.
