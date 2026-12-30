## Why

A managed Codex window starts a dedicated App Server and a TUI. Explicit
Codex configuration overrides currently reach only the TUI, leaving the
server on its own defaults. A user needs the server to apply the supplied
settings when using the managed Message delivery route.

## What Changes

- Forward explicit Codex configuration overrides in their original order
  to the dedicated App Server on launch and resume.
- Keep the TUI arguments, named profile rejection, and configuration files
  as they are.

## Capabilities

### Modified Capabilities

- direct-delivery

## Impact

The Unix managed Codex launcher and its argument fixture change.
