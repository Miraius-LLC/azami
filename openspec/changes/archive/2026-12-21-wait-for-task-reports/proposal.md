# Wait for Task reports

Superseded by [held Task report waits](../2026-12-25-return-task-reports-from-held-waits/proposal.md) and [waiting for all open Tasks](../2026-12-29-wait-for-all-open-task-reports/proposal.md).

## Why

Coordinators repeatedly run `task reports` to find the first Member ready
for another Task. One bounded read operation should wait for a Result
and identify the reporting Member so the coordinator can act immediately.

## What Changes

- Add `azami task wait TASK... --run RUN --as-member MEMBER`
  with a finite overall timeout and explicit actor selection.
- Return as soon as the first Result is observed, including an existing
  Result, without waiting for other targets. Return its Task, Member,
  and Report IDs plus the remaining Task IDs as unconfirmed.
  Read Report bodies separately with `task reports`.
- Reuse existing paginated Report reads and read-only retries. By default only
  Result satisfies wait; optional --progress also returns on unseen progress.
  Return a resumable --after cursor and latest observed progress metadata per
  Task, without bodies. Waiting never closes or cancels work.
- Space unsuccessful polls within the overall deadline and prevent one
  large Report history from indefinitely delaying other targets.
- On timeout, state that no Result was observed before the deadline and
  provide a repeat-wait command; preserve authentication and read failures.

## Capabilities

### Modified Capabilities

- `formation-cli`: Add bounded any-Result waiting alongside `task reports`.
  The base currently lives in `expose-formation-cli`; these are additive
  requirements, not replacements of its reads or authority contract.

## Impact

CLI arguments, executable Member preparation, shared-client read composition,
localized output, focused tests, and CLI documentation change. No server RPC,
stream, protocol binding, Ledger write, storage migration, or new dependency
is required. `organize-cli-by-noun` owns the command layout; this change adds
`wait` under `task`, without a `formation` prefix or package rename.
`discover-member-identity` owns omitted Run/Member selection; both flags
remain required here.

`rename-assignment-to-task` lands first and owns the domain, CLI, and
identifier rename; this proposal builds on its Task names.
