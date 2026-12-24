## Why

A fresh Ledger at an existing HTTPS origin cannot authenticate a Worker
credential issued by the previous Ledger. The local credential blocks a
fresh join, and the previous Node's Receipt selection can block managed
delivery even after a new join succeeds.

## What Changes

- Add `azami worker forget SERVER` to clear the local Worker credential
  for one origin so the usual approved join can create a new Node.
- Let managed Receipt intake follow a newly authenticated Node after the
  previous child detaches. Keep each Node's evidence in its own queue.

## Capabilities

### Modified Capabilities

- `worker-connection`: Recover local Worker registration and managed
  Receipt intake after rebuilding a Ledger at the same origin.

## Impact

Worker CLI, protected credential storage, managed Receipt attachment,
and the Worker recovery instructions. The Server protocol and Ledger
schema stay the same.

## Closure

The previous forget/join replacement commands were retired. `node add SERVER` verifies the original registration or asks for confirmation before starting a new approved enrollment. Receipt intake remains scoped to the authenticated Node.
