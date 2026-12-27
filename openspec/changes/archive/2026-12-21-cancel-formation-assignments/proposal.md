Superseded by [Task cancellation and its notice contract](../2026-12-27-deliver-task-cancellation/proposal.md) and the [current cancellation handler](../../../../apps/server/src/run_commands.rs).

## Why

An Assignment can become unnecessary or impossible to finish. Accepting a result
requires a recorded Result Report, leaving the Run open when none can arrive.

## What Changes

- Add a reasoned `azami assign cancel` operation for the Run Operator and current
  coordinator.
- Record cancellation as a distinct terminal Assignment outcome and retain its
  history and Delivery evidence.
- Preserve the existing input safety gate and document the separate recovery
  operation for admitted input whose outcome remains unknown.

## Capabilities

### Modified Capabilities

- `formation-run-lifecycle`: Add Assignment cancellation and its Delivery gate.
- `formation-cli`: Expose cancellation with authenticated actor selection and
  typed recovery.
