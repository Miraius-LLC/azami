## Why

A fresh Codex window on an ordinary terminal uses a different launch and delivery
path from an explicitly resumed Codex window. Report delivery can stop before
the Worker receives an offer.

## What Changes

- Use the existing dedicated Codex launcher for an ordinary interactive
  `azami agent create codex` on macOS and Linux. Open the standard Codex
  interface and use the seated CLI for Task operations. Keep the Windows
  owned launcher and its manual Task tools until the Windows launcher migration.
- Verify and publish the new conversation before its first human prompt.
- Write App Server diagnostics to the private launch directory.
- Resolve the registered terminal adapter for a dedicated launch before its
  Worker starts. Verify that the invoking process belongs to the target
  terminal before selecting its listener.
