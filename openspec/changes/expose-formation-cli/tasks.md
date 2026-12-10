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
- [ ] 2.1.2 Connect seating to the authorized observation view, expose the remaining
  clap commands, and generate completion. Verify ordering, one intent per
  invocation, and the removal of raw observations from user inputs.
  Operator start, seating, end, and status plus Member assign, report, inbox, and status have English and Japanese clap help. Uncertain starts, seating changes, assignments, and reports direct the caller to read the affected Run. Completion generation and checks are deferred to v0.0.3.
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
- [ ] 3.2 Test command help and completion, language prefix ordering, protected credential input, identical English JSON diagnostics across display languages, and equivalent CLI and picker outcomes for shared intents.
- [x] 3.3 Test successful commits with missing notifications, bounded inbox paging, response loss, and retry with and without an idempotency guarantee. Assert that a seating command conflict and each client failure use the owning mapping for both process status and JSON.
- [x] 3.3.1 Test partial Delivery evidence in Run status and inbox reads before and after the Agent Hook receipt is recorded.
- [x] 3.3.2 Recover identical seating intent after a Role is vacated without appending events. Cover changed intents, legacy records, and reader admission.
- [ ] 3.4 Measure CLI startup, shared client round trips, and Ledger operations against the shared latency plan with fixed Run fixtures. Record load, sample counts, percentiles, and failures in `docs/experiments`. Measure asynchronous Delivery and interactive selection separately.

## Deferred after v0.0.2

- [ ] 3.2a (MCP) Verify equivalent CLI and MCP outcomes for shared intents.
