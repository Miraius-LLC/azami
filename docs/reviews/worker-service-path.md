# Worker service PATH verification

The installer saves only absolute PATH entries in the existing environment
allowlist. Reinstallation retains the saved PATH; changing it requires uninstall
and install. Existing minimal-PATH manifests retain their format and ownership
checks. Both service managers consume the same saved environment and native
Codex resolver.

## Verification

- The focused service suite passed (34 tests; 3 existing OS integration tests
  ignored), before the final two regression cases were added.
- All five PATH regression tests passed, including a disposable HOME with Codex
  only in `.local/bin`, a separate required node runtime, legacy manifest
  ownership, repeat installation, and missing-Codex JSON diagnostics.
- Final `mise run check`: exit 0; 746 tests passed, 36 skipped. PostgreSQL
  integration requires the disposable CI service and was not run.
- OpenSpec strict validation: exit 0, 42 items passed. `git diff --check`: exit 0.
  OpenSpec task 1.10 is complete; the three previously pending service stages
  and acceptance tasks remain pending.
- No real LaunchAgent, systemd service, user configuration, or live Worker was
  changed. Real registered-service delivery and Linux service execution were
  not run on this Mac. The new tests use executable fixtures and the same native
  resolver as delivery; they do not claim end-to-end delivery coverage.

## Deferred delivery investigation (no implementation)

Reconnect recovery exists for pending deliveries. The server recovery queue
(`apps/server/src/workers/registry.rs`) reads pending reoffers through storage.
`Run::delivery_reoffer_target` in `domain/formation/src/run.rs` rejects a Delivery
with a recorded deferral, including `NoEligibleNativeRoute`. Storage's
`reoffer_unadmitted_delivery` uses the same eligibility rule, so retrying the
original task creation command does not revive that Delivery either. Repairing
PATH and reconnecting therefore cannot retry this terminal outcome.

The smallest conservative extension is an explicit authorized retry for the
same open Task, registering a new Delivery ID through the existing registration
and fenced-offer machinery. `Run::register_delivery` already supports another
Delivery for an existing Task. Preserve the old deferred event and avoid clearing
its terminal state. Add the application/storage transaction and CLI entry point,
checking current Task generation, seat, session, and an eligible deferred outcome
without accepted input or receipts; preserve command idempotency. Review inbox
projection and concurrent retry behavior in tests. This can avoid cancelling and
recreating the Task without rewriting historical events. Simply removing the
reoffer deferral check would also affect input admission and old-reader semantics
and is not a complete fix. No retry behavior was implemented in this change.
