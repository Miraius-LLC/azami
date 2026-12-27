# Proposal

## Why

A Member can keep working or waiting on a question after the coordinator cancels its Task: cancellation is visible through inbox/status and late Report rejection, but is not delivered to the conversation. Two such blocked Members were reported in the current Run; the frequency beyond that report is unknown.

## What Changes

- Make successful `azami task cancel` atomically record one cancellation Message and its Delivery intent for the canceled Task's current assignee, alongside the cancellation Event; dispatch asynchronously through the existing Worker.
- Recover committed but never-reserved notices after restart with one conditional initial reservation; protect seating against unresolved notice input even when the recipient has no open Tasks.
- Give cancellation notices an explicit Delivery purpose and eligibility rule. Preserve the prohibition on delivering ordinary work for closed Tasks and preserve session binding, admission fencing, reconciliation, and Receipt provenance.
- Prefer verified Codex queue and Claude Code socket routes. Do not interrupt tools, roll back work, bypass approvals, or equate notice acceptance with stopped work. Do not add a command or a user setting.
- Expose notice identity and evidence through existing cancel output, inbox, and status. Explain closed-Task recovery through inbox and document delivery limitations.
- Require disposable real-provider acceptance trials for working, question-waiting, and approval-waiting sessions before claiming those states are supported.

## Capabilities

### New Capabilities

None. Reuse the existing capability names below, currently owned by pending changes rather than consolidated specs.

### Modified Capabilities

- `formation-run-lifecycle`: cancellation atomically creates a notice while retaining authority, terminal Task state, and unresolved-input protection (baseline: `cancel-formation-assignments`).
- `message-delivery`: explicit cancellation purpose, eligibility, message rendering, and recovery through the existing handoff pipeline (baseline: `add-message-delivery`).
- `formation-cli`: expose cancellation notice evidence and guide late Reports without new commands (baseline: `cancel-formation-assignments` and `expose-formation-cli`).

## Impact

Formation domain, application commands/reads, storage event compatibility, server Worker dispatch, protocol and generated bindings, Worker message rendering, CLI output/help, and member guidance. No new dependency or database pool is expected. Old event payloads remain unchanged; activation of new event kinds requires compatible ledger readers, and dispatch requires a Worker that advertises cancellation-purpose support. This proposal changes no executable behavior and does not run provider trials.

Dependencies: preserve the established cancellation and Message Delivery contracts and the current Task CLI naming. Guarded Herdr text submission is a separate pending change; this proposal does not make that route available or depend on it for acceptance.
