# Design

## One deadline and one authority

Use the existing single serving Server, stable origin, and Worker reconnect.
Start one monotonic deadline at command entry and pass the remaining time
through connection, handshake, Member preparation, execution, and outcome
lookup. Keep the resolved unary budget, currently 10 seconds by default
or 30 seconds for replay-eligible commands. For `task wait` use its
existing overall timeout, with each unary step capped by the smaller
remaining budget. Keep the existing bounded backoff. A reconnect or
credential refresh never resets a deadline. A permanent outage returns the
existing deadline or uncertainty diagnostic within that budget.

| Evidence | Action |
| --- | --- |
| The connection attempt failed before this request could be sent | Wait for transient connect refusal or interruption. Fail configuration, TLS verification, and protocol incompatibility immediately. |
| The authenticated Server explicitly refused before execution | Wait only for a typed short-lived readiness, drain, or verified observation-recovery refusal. An arbitrary HTTP 503, disconnect, timeout, or generic error after possible write dispatch gives no such proof. |
| A write may have executed | Use the same origin and the original Command ID to look up a matching recorded result under the original authority. An empty lookup is inconclusive while the original attempt could still commit. Resume submission only after definitive pre-execution or no-commit evidence. Keep the original ID and intent for any resubmission. |
| The binding changed, authority was refused, or an opaque credential was rejected | Return the refusal immediately. Preserve the existing redaction and command-specific guidance. |

Keep the Team, Member, and committed placement identity selected by the
command, along with its verified Node, pane, and session. Revalidate the
same binding on every re-preparation and before execution. Match the
placement Event ID where available to catch a move away and back. A
command that has yet to resolve an implicit selector may retry preparation.
Once it selected a placement, it cannot infer a different one. Keep the
original Report stdin, target, cursor, and progress/result selection.

Use the existing recorded-command lookup and intent comparison under the
ledger fence. Return a matching result without another append. Return
conflict for a differing intent. A read-only lookup can use a private
Formation entry operation if the existing path cannot return the result.
A missing row alone never proves non-execution. Only accept no-commit
evidence when the original execution can no longer commit and no effect
could have escaped the transaction.

An opaque `client_member_credential_rejected` from the A/A trial is
insufficient evidence of recovery. The trial did not isolate its cause.
Allow the existing typed observation-unavailable condition only after
the Server has authenticated the Worker and checked the requested current
ledger seat, before dispatch. A missing or stale projection at that stage
can wait. A different session, revoked Worker, missing seat, wrong role
or denied permission exits immediately.

For a prepared command invalidated across a restart, bind the protected
preparation to an opaque Server process incarnation. Return an explicit
pre-execution expiration when the authenticated Worker presents a
preparation associated with a different incarnation. The client accepts
this signal only for its own preparation from the same origin in this
invocation, then obtains a new preparation for the original placement.
An incarnation identifies a process and confers no authority. Keep it
inside protocol metadata. An unrecognized proof without independently
verifiable expiration remains opaque. Use the Worker-authenticated
Formation entry path for this recovery. Preserve existing callers'
failure handling for peers or paths that cannot furnish this evidence.
Exercise this boundary separately by switching processes between
preparation and execution.

Keep routine recovery silent for the first second. If the command
continues waiting, emit at most one localized status line on interactive
stderr, for example “Waiting for the Azami server to reconnect.” For a
verified observation delay say that the command is waiting for the seat
to be verified again. Keep machine output on its existing JSON contract
and avoid progress lines in pipes and noninteractive output. Never
include a token, argument value, Report body, or another actor's identity.
Use the existing terminal diagnostic at expiry and preserve any original
Command ID needed for safe recovery.

## Activate on the first committed Event

Reader registration, renewal, and retirement currently call the same
eager activation routine. The measured candidate activated
`delivery_deferred` v3 and `run_roles_added` v1 when it opened the
Ledger, even though neither format was used. The old reader then
refused admission. See [trial results](../../../docs/experiments/server/develop-server-swap.md#results).

First-write activation is safe with the existing shared writer fence,
provided every gated append flows through it. Keep reader advertisement,
expiry, and admission checks. Remove eager activation from all three
lease paths. Within the existing atomic command transaction:

1. Resolve replay, actor, intent, and the actual Event encodings. Check
   writer eligibility and obtain database time under the writer fence.
2. For each inactive gated pair selected for append, require that the
   current writer and all live registered readers support the exact pair.
   An incompatible reader blocks the new encoding. Use an existing
   semantically equivalent encoding only where the current contract already
   permits it. A read-only readiness or optional-encoding probe cannot
   activate a pair.
3. Insert the activation and the first row using it together with the
   recorded Command ID and the rest of the append. Roll back all of them
   when the transaction rolls back. An unconfirmed COMMIT is reconciled
   through the recorded command. Previously committed activations remain
   monotonic, even if their rows are later removed.

Use the same SQLite immediate transaction and PostgreSQL advisory writer
lock as reader registration and renewal. An incompatible reader admitted
first blocks the new encoding. A successful first write admitted first
makes the older reader's registration fail. Expired readers may be
excluded using database time under the fence. Keep the existing
fail-closed lease enforcement, and verify an excluded reader cannot renew
or continue serving across activation. A transaction which merely selects
a version and then chooses a fallback must leave that unused version
inactive. Audit callers of `require_active` and the separate offer,
deferral, Report, and seating append paths for this distinction.

Wait for the previous process to exit before the candidate registers.
An unmodified eager-activation process can still activate every supported
pair during retirement if it overlaps a candidate registration. This
proposal supports sequential replacement and does not depend on mixed
lease implementations obeying the new activation policy.

An approved previous reader can reopen a Ledger before the first new
format is committed, subject to the existing schema checks and all
previously activated pairs. Keep existing activated rows and persisted
payloads. Ledgers already promoted by the eager activation code can
still require a compatible fallback. This change preserves the public
release cutover and the requirement to verify reuse against the actual
deployment history.

## Acceptance

Extend the [active-work trial](../../../docs/experiments/server/develop-server-swap.md#revisit-conditions)
using the same Task and hook ledger counters. On disposable PostgreSQL 19
with SCRAM run at least five same-build replacements and five approved
old-to-new development replacements per transport. Use local loopback HTTP
and separate client/Worker and Server hosts with verified HTTPS. Keep
stable origin, enrolled Worker, and active Teams. Continue `task create`,
`task write`, `task read`, `task wait`, and hook receipt intake throughout.
Require zero failed commands, missing requested effects, duplicate effects,
or manual recovery in the routine cohorts. Preserve failed runs, record
monotonic interruption intervals and reconnect times, and show that
sub-second waits stay silent.

Inject pre-dispatch refusal, a lost reply after COMMIT, a pending-result
wait, and the prepared-entry restart boundary. Prove that reconciliation
returns the committed result once. Test true permission denial, binding
changes, opaque credential rejection, unproved outcomes, prolonged outage,
and cancellation separately from routine replacements. Verify rollback
before first use and refusal after the first incompatible Event, retaining
all successful writes. Exercise the registry races on both storage
backends.
