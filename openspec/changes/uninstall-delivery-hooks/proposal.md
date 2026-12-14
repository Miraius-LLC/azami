## Why

Operators need a supported way to remove Azami delivery receipt hooks from
their normal Claude Code and Codex settings. Operators must be able to remove the receipt hook while retaining their
other integrations and configuration.

## What Changes

- Add `azami hooks uninstall` as the counterpart of `azami hooks install`.
- Preserve unrelated settings during installation and removal.
- Remove managed receipt hooks without contacting the Worker or a provider.

## Capabilities

### Modified Capabilities

- `message-delivery`: Local installation and removal of delivery receipt hooks.

## Impact

- The CLI, its localized failure messages, and provider settings tests change.
- The receipt protocol and delivery state remain unchanged.
