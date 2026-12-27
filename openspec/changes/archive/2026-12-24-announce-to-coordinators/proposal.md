# Announce to coordinators

Retired. The current Message command addresses one recipient. This archive
preserves the final closeout of the former broadcast change. Its delta was
not applied to the main specs. See the
[retirement requirements](../../use-enrolled-nodes-for-daily-operations/specs/node-enrollment-administration/spec.md#requirement-retire-cross-team-announcements).

## Why

An operational update such as a scheduled restart should reach the active
coordinators without creating Tasks or sending the same Message by hand
to each Team.

## What Changes

- Add `azami message write --all-coordinators` for a seated coordinator and
  the same destination with `--operator` for an authenticated Operator.
- Address only current coordinator seats on active Teams under that
  Operator on the connected Server. A seated sender excludes every
  coordinator seat sharing their verified Node, pane, and session.
  An Operator includes every eligible coordinator.
- Record private Messages for each recipient and use at most one native notice
  per shared Node, pane, and session binding. Refuse over-limit audiences
  before preparing a write.
- Return one public Command ID for read-only lookup. Show the recorded
  count, each recipient's notice state, and any Teams skipped for missing
  coordinator seats. Any reply address comes from
  the text supplied by the sender.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `team-messages` (introduced by `add-team-messages`): one explicit
  announcement destination, Operator authorship, and recipient-scoped
  results under the existing Message write and lookup flow.

## Impact

CLI parsing and diagnostics, Formation entry authority, Message storage
and receipts, and notice text. Reuse the existing ledger actor fields,
mailbox, and Delivery for this path.

Depends on [Add Team Messages](../2026-12-27-add-team-messages/proposal.md).
