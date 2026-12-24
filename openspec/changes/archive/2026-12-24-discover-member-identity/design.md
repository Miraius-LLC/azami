# Design

## Context

`MemberArgs` requires Run and Member IDs (apps/cli/src/formation.rs:609).
The executable resolves a unique live pane/session and pins the origin
(apps/azami/src/main.rs:480), then the Worker library prepares, rechecks,
and exchanges that exact Member's credential. The server verifies the
requested seat (apps/server/src/workers.rs:297). None of these calls can
find an unknown Run ID. After the naming changes, Operator `run status`
and `task cancel` retain Member CLI forms; `run start`, `run seat`, and `run end` currently do not.
See proposal.md for motivation.

## Goals / Non-Goals

**Goals:** Reuse the existing local verification and server authority
boundaries for a small, read-only discovery path and useful diagnostics.

**Non-Goals:** Automatic actor switching after rejection, ended-Run
discovery, enrollment changes, new Member lifecycle commands, or pane
readiness presentation. Global command layout and Advanced help grouping
belong to `organize-cli-by-noun`; keep `domain/formation` unchanged and
introduce no `azami formation` prefix.

## Decisions

### One noun and verb for current identity

Use `azami member current` with no command arguments or identity selectors;
existing global language and JSON options remain available. It returns
Run, Member and Role for the caller, following the chosen noun/verb layout.
`organize-cli-by-noun` owns placement and help grouping, while this change
owns discovery and the command's result contract.

Return `result.seats`, sorted by Run ID then Member ID, containing
`run_id`, `member_id`, `role`, and per-seat `next_commands` with one
shell-quoted Member status command carrying explicit Run and Member IDs.
Use `azami run status --run RUN --as-member MEMBER` from
`organize-cli-by-noun`, without introducing an alias here. Verify each
rendered command against that command tree.

An empty verified set is success (exit 0) with `seats: []`, English JSON
`guidance` asking the Operator/coordinator to seat this agent, and result-level
`next_commands: ["azami member current"]` to recheck after seating.
Nonempty results have null result-level guidance and no result-level
recovery commands; the next action belongs to each seat. Terminal output
lists every seat and its status command and explains that multiple results
require explicit Run/Member selection. Failed verification remains a typed
Member connection failure, not an empty set. Never show tokens, preparation
proofs, or raw session IDs.

### One narrow discovery read, not a new credential mechanism

Add `WorkerService.DiscoverMemberSeats`, gated by the advertised
`worker.member_identity` capability. The request carries the locally
observed pane/session internally, never as user-supplied CLI flags; Node
identity comes only from the authenticated enrolled Worker credential.
The response contains matching active seats and the connection generation
and binding revision used to validate them. No Operator token is used.

Reuse MemberConfiguration, provider activation and unique-pane observation,
origin pinning, the Worker credential store, and verify_local_binding.
Verify locally before requesting discovery and recheck the same binding
before displaying the response. The server requires a live Worker,
current observation, and matching Node/pane/session; it reads current
occupants from non-ended Runs and rechecks the observation generation and
binding around that read. A changed binding fails the read; no partial
results are printed. Roles come from current Run state, not client claims.
A verified live binding with zero current seats yields the empty result.

This is point-in-time discovery, not authorization for a later command.
Subsequent Member commands still use the existing preparation, local
reverification, credential exchange, and server authority checks. Discovery
does not mint or persist credentials. An environment pane ID must match a unique live provider observation and
an authenticated Node's current server binding. These checks reject absent,
ambiguous, mismatched or stale observations; they do not authenticate which
pane launched the calling process. The OS user with access to the Worker
credential and provider is trusted. Setting HERDR_PANE_ID to another real
pane on that Node can return that pane's Run, Member and Role. Isolation
between agents sharing that OS user is outside this boundary; no new process
identity or same-user impersonation protection is introduced.

The new RPC is needed because existing Member calls require the unknown
IDs, while the picker view requires Operator authority. Avoid broad Run
listing, scanning local credentials, or weakening picker authentication.
Use application/storage interfaces to enumerate matching active seats;
create no pool outside storage, no new Event, and initially no persistent
index or migration. Return all matches without silent truncation; if the
complete read cannot fit the unary budget or transport limits, fail the
read rather than choose or display a partial set.

### Static next action on a definitive rejection

For an Operator invocation rejected as `client_authentication_failed` or
`run_actor_required`, put `azami member current` first in next_commands, once.
Missing local Operator credentials count as a definitive rejection. Apply
the same rule to `pane list` and other Operator commands without a Member
form: the hint offers identity inspection, not conversion of that command.
Do not check pane environment, provider, server capability or seating to
render this static hint. Make no additional local IPC or network calls.

Preserve original code, exit status, retry_safe and existing next commands
in their original relative order after that hint, removing duplicate hints. Preserve message text except for local-credential absence versus
remote-rejection wording owned exclusively by `explain-cli-mistakes`. No rejection handler performs discovery, selects a seat,
prints a guessed Member form, or reruns the operation. Uncertain outcomes,
timeouts, configuration errors and Member invocations retain their original
diagnostics, except for definitive Member binding-rejection guidance owned
exclusively by `explain-cli-mistakes`. That change owns safe diagnostic
content and the static Member hint; this change owns discovery and the
static Operator hint. Share hint deduplication without adding communication
or distinguishing missing Runs from mismatched Members. All other Member
and uncertain outcomes remain unchanged. A later explicit `member current` reports its own outcome;
its failure cannot replace the earlier command's diagnostic.

### Required v0.0.3 second stage: optional selectors for Member commands

After explicit discovery and static guidance, complete a required v0.0.3 stage for
Member-mode commands to omit `--run` and/or `--as-member`. Reuse verified
active-seat discovery: fill missing values only when the complete verified
seat set contains exactly one matching seat after applying supplied selectors.
A partial selector may select one matching seat from multiple active Runs.
Zero matches, multiple matches, a supplied-value mismatch, or failed verification
stop before command dispatch, with an actionable typed failure and
`azami member current` guidance. Fully explicit selectors retain their
existing validation path. Never overwrite supplied IDs.

This resolution is part of an intentionally invoked Member command, not
recovery from an Operator rejection. Preserve the existing credential
exchange and current-authority checks after resolving the selectors.
Dual Operator/Member commands must retain an explicit way to choose Member
mode when both selectors are absent; coordinate that syntax with
`organize-cli-by-noun` before applying this required second stage, rather than treating
missing Operator credentials as intent to change actors. The second-stage
task includes that interface agreement and is not a prerequisite for the
explicit `member current` and static-hint stage.

## Risks / Trade-offs

- Explicit discovery can fail or become stale: use the existing unary
  budget and typed failures; static rejection hints add no communication.
- Seating can change after a read: return only point-in-time identity and
  leave authorization to the normal Member command path.
- A Worker can inspect its own binding-scoped seats: retain the existing
  Worker trust boundary and never allow arbitrary Node or global Run reads.
- In-flight contracts are not archived: keep this new capability additive
  and reference expose-formation-cli, connect-workers-to-server, and
  add-server-client rather than duplicating their credential requirements.

## Migration Plan

Follow ADR 0002 boundaries and ADR 0003 additive protocol/capability rules;
commit regenerated bindings with implementation. New clients against old
servers return client_protocol_incompatible with azami --version for an
explicit `member current`; static rejection hints do not probe capability.
Old clients and existing Member issuance remain unchanged. No Ledger or
credential migration is proposed; rollback removes the feature without
altering stored Run data. CLI failures follow docs/conventions/cli.md and
ADR 0004 actor provenance and recovery rules.
