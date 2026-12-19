# Tasks

## 1. Qualify the launch

- [ ] 1.1 Qualify the installed protocol versions in disposable panes.
  On Windows 11 x64 as a standard user and on macOS, start Codex on stdio
  and get the exact thread ID with zero prompts. On macOS do the same with
  Antigravity ACP v1 and its session ID. Verify launch-scoped tool
  registration for both providers and record the version and outcome.
- [ ] 1.2 Exercise user input, response display, normal approval, refusal,
  interruption and exit on all three combinations. Verify timeout, EOF, abrupt owner exit
  and exit during approval cancel pending input and leave no launch-owned
  children or live tool endpoint. Attempt a second conversation on the
  same launch and require exit and fresh seating to change conversations.

## 2. Integrate seating and authorization

- [ ] 2.1 Connect the verified owner to the existing Worker observation and
  picker. Before handshake completion the picker excludes the pane. After
  completion the selected Node, pane and revision belong to the owned launch.
  Check an adjacent pane, replaced owner, provider exit, lost continuity,
  delayed messages, and the same provider ID with a new launch. Require old
  placement and command proofs to fail even with explicit selection.
  On Windows also reject live Herdr and ownership endpoints from another
  logon of the same account and from another user.
- [ ] 2.2 Expose only Task list and Result write through the launch-scoped
  adapter. Verify there is no Worker or Operator bearer in provider
  configuration, inherited environment or tool replies. On all three
  combinations seat the Member with the picker, create a Task from a
  separate coordinator, list it, write a Result, then read and close it
  from the coordinator. Run the same-build flow across machines.
- [ ] 2.3 On all three combinations pause a read after Prepare and again
  before delivery of the response. Disconnect or replace the launch and
  assert zero Task content returned. Pause Result after Prepare but before
  Execute and assert zero Result RPCs and no Ledger change after revocation.
  Also hold a sent Execute before transactional admission, observe
  withdrawal on the Server and release it. Require no Report or command
  effect. Lose the response after possible admission and require authorized
  reconciliation with the original ID and no second write. Test SQLite
  and PostgreSQL at the admission boundary.

## 3. Retire the stock Codex path and qualify the release

- [ ] 3.1 On a matched deployment refuse reads, writes, seating, automatic
  input and new Receipts for independently launched Codex on every
  supported OS. Exercise an old placement, an old advertised observation,
  a hook and explicit selection. Confirm ordinary Codex terminal work
  remains available. Qualify the migration from stock macOS Codex, including
  draining old deliveries, explicit reseating and actionable guidance.
- [ ] 3.2 Verify a Windows manual-only Worker defers before reservation.
  On a mixed Node run eligible Claude Code Task and Message traffic while
  assigning work to manual owned and stock Codex targets. Check initial,
  retry, recovery and hook-report paths for zero input permits, submissions
  and Receipts for ineligible targets. Check capacity release, unchanged
  eligible delivery and true Receipts under load.
- [ ] 3.3 Record the approved release scope for owned automatic Delivery.
  For the manual route, update onboarding, picker guidance, role guides,
  operations and release notes, and qualify Windows packaging via
  [the Windows tasks](../support-native-windows-worker/tasks.md#3-publish-the-manual-workflow-through-winget).
  Keep v0.0.3 gated on Windows Codex, macOS Codex and macOS Antigravity.
  If automatic owned Codex Delivery is included, qualify it in a separate
  change before release. Run the workspace, OpenSpec and documentation
  checks for the implementation candidate.
