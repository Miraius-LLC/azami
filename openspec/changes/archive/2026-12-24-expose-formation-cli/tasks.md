# Tasks

## 1. Wire Formation operations

- [x] 1.1.1 Define typed Run intents and shared authorization in `packages/application`. Pass the authenticated Client or Worker principal to server handlers.
- [x] 1.1.2 The Run lifecycle implementation owns Assignment, report, and Run end writes. Reuse 1.1.1 and verify the actor and current binding in the ledger transaction.
- [x] 1.2.1 Build the CLI’s Operator client from shared settings and the protected Client credential store. Pass the credential through to server authorization so the Run actor comes from the authenticated identity.
- [x] 1.2.2 Use Worker-issued Member tokens for the verified local binding. Check current Run, Role, and Assignment authority and preserve Member actor provenance.
  Assign, report, inbox, and Member status exchange the invoking pane’s current observation for a Worker-issued Member credential. Save successful enrollment results through `CredentialStore::save_enrollment` when the shared client enrollment API is available.
- [x] 1.3 Reuse picker observation resolution for start and seating. Submit all seating in one operation under the Run lifecycle preconditions.
  Operator start and seating use the picker observation view and submit one write with its preconditions.
- [x] 1.4.1 Project authorized Ledger-backed Run status and bounded Member inbox pages in the application layer.
- [x] 1.4.2 Connect the protocol, server, and shared client to the projections. Include stored report bodies and available Delivery evidence, preserve command identity, and recover through the shared client retry rules.

## 2. Publish the command surface

- [x] 2.1.1 Expose Operator Run end through clap and the shared client. Add the
  seating write RPC with the confirmed plan and binding preconditions.
- [x] 2.1.2 Connect seating to the authorized observation view and expose the remaining
  core clap commands. Verify ordering, one intent per invocation, and the
  removal of raw observations from user inputs.
  Operator start, seating, end, and status plus Member assign, report, inbox, and status have English and Japanese clap help. Uncertain starts, seating changes, assignments, and reports direct the caller to read the affected Run.
- [x] 2.1.3 Support repeated `--reseat SOURCE=DESTINATION` selections in one Operator seating plan. Verify an atomic exchange preserves Member identity and session binding in the CLI smoke test, and cover the flag in English and Japanese help.
- [x] 2.1.4 Expose the read-only Operator pane list through `run panes`.
  Verify that it needs no Run selector, rejects seating arguments, and
  presents the observation fields needed to confirm initial seating.
- [x] 2.1.5 Read Assignment reports through `assign reports`. Exercise the
  Coordinator's paged read before closure and keep the verified Member
  identity and report visibility rules.
- [x] 2.2 Render human output through shared i18n and support leading root `--lang`. Share JSON output types, enum codes, exit statuses, retry safety, and next actions with the existing failure contract.

## 3. Verify behavior and latency

- [x] 3.1 Test the Operator, current coordinator Member, and assigned Member separately. Cover first and follow-on start, recovery from rejected Member tokens without replay or actor change, stale seating after a binding or open Assignment changes, end preconditions, scoped reads, and cross-Run denial.
- [x] 3.2 Test core command help, language prefix ordering, protected credential input, and identical English JSON diagnostics across display languages.
- [x] 3.3 Test successful commits with missing notifications, bounded inbox paging, response loss, and retry with and without an idempotency guarantee. Assert that a seating command conflict and each client failure use the owning mapping for both process status and JSON.
- [x] 3.3.1 Test partial Delivery evidence in Run status and inbox reads before and after the Agent Hook receipt is recorded.
- [x] 3.3.2 Recover identical seating intent after a Role is vacated without appending events. Cover changed intents, legacy records, and reader admission.

Controlled measurements from task 3.4 moved to
[Formation CLI measurements](../../measure-formation-workflow/tasks.md#4-measure-formation-cli-operations).

## 4. Explain pane readiness in v0.0.3

- [x] 4.1 Extend `pane list` with the evidence-based seating statuses and
  per-row guidance in the design. Reuse pending-identity detection and
  the existing localized message from Worker connection task 2.3.1.
  Keep the protocol, credentials, and seating preconditions unchanged.
- [x] 4.2 Add the `seating` JSON object without changing existing fields,
  values, or nullability. Keep English JSON guidance independent of the
  display language and localize terminal guidance.
- [x] 4.3 Verify current ready, current pending, stale (including retained
  pending evidence), unavailable, unknown enum/action, missing revision,
  inconsistent evidence, mixed rows, empty views, and pending-to-ready
  refresh. Assert safe next actions, shared pending guidance, existing
  JSON compatibility, and no agent input or seating mutation. Preserve
  request-failure classification and test English/Japanese output.
- [x] 4.4 Update the public pane-inspection documentation, run strict
  OpenSpec validation and the relevant CLI checks, and run the workspace
  check before pushing the implementation. Record what ran and any skips.

These tasks extend completed task 2.1.4. They do not reopen completed
work or include Member self-discovery or authentication recovery.

## Deferred after v0.0.2

- [ ] 2.1.2a (v0.0.3) Generate completion from the clap command tree.
- [ ] 3.2b (v0.0.3) Test generated completion and verify equivalent CLI and picker outcomes for shared intents.

CLI and MCP outcome parity from task 3.2a moved to
[MCP tools task 2.4](../../define-mcp-tools/tasks.md#2-serve-the-phase-1-tools).
