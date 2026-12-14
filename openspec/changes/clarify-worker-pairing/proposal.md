# Clarify Worker pairing output and input

## Why

The current Worker pairing command prints two unlabeled lines, and join
waits for visible terminal input without explaining what to paste. The
first v0.0.3 TODO item should make this existing enrollment flow usable
without requiring users to infer the meaning of either line.

## What Changes

- Label the Node ID and pairing input in the terminal result. Put the
  pairing secret alone on a line, immediately after its label.
- Show the next `azami worker join SERVER` command without embedding a
  secret. Send instructions and prompts to standard error and use the
  existing presentation-language rules.
- Prompt for hidden input when join reads a terminal. Preserve the
  current first-line behavior for pipes and redirected files.
- Preserve pairing's rejection of JSON and nonterminal standard output,
  Operator token input for pairing/revoke, and all enrollment and storage
  contracts.
- **BREAKING** for consumers scraping terminal output: the documented
  unlabeled two-line pairing display gains labels. There is no supported
  machine-readable pairing-secret output to migrate.

## Capabilities

### Modified Capabilities

- `worker-connection`: Add requirements for the CLI presentation and
  input of the existing Worker enrollment flow. This capability currently
  lives in `connect-workers-to-server`; these are additive requirements,
  not a replacement of its enrollment/reconnect requirement.

## Impact

Implementation will touch Worker command dispatch and terminal I/O in
`apps/azami`, help and localized messages in the CLI/i18n boundary, focused
CLI tests, and the enrollment examples in `docs/getting-started.md` and
`docs/conventions/cli.md`. A terminal input dependency may be needed;
select it during implementation under the existing dependency rules.
No protocol, server authorization, Ledger, or credential-store migration
is required.

The separate `trust-private-network-certificates` change owns private CA
export/import and exact-origin trust (tasks 0.1-0.4), then short-code
approval (tasks 1.2 and 1.4). This change only improves the existing
pre-issued pairing input and does not implement or amend that proposal.
ADR 0003's current authentication contract remains in force.
