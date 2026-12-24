## Why

A fresh Codex window on an ordinary terminal uses a different launch and delivery
path from an explicitly resumed Codex window. Report delivery can stop before
the Worker receives an offer.

## What Changes

- Use the existing dedicated Codex launcher for an ordinary interactive
  `azami agent create codex` on macOS and Linux.
- Verify and publish the new conversation before its first human prompt.
- Write App Server diagnostics to the private launch directory.
