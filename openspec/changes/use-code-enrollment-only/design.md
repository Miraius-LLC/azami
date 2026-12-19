## Context

The release starts with a fresh Ledger under
[ADR 0013](../../../docs/adr/0013-fresh-ledger-release-cutover.md). In the
current implementation the configured Client bearer can authorize ordinary
requests and enrollment decisions. A code-enrolled Client can authorize
ordinary requests, while the Server still expects the configured bearer for
approval and recovery. Deleting `AZAMI_TOKEN` first would strand the first
Operator and administrators recovering a deployment.

This change uses the existing Client, Worker, and Member scopes. It
preserves the existing enrollment proof, verification phrase, protected
pending record, and idempotent recovery. Code enrollment continues over
verified HTTPS. A compatible code-enrolled Client continues to act as the
deployment Operator for ordinary operations.

## 1. Establish the administrator boundary and Windows Client storage

### Server-local administration

Expose a Server administration command through a protected local endpoint
owned by the running Server. Use the operating system's account and local
endpoint permissions to restrict access to the deployment administrator
or the explicitly authorized Server service account. The endpoint is not
part of the public HTTP listener, and an address on loopback is insufficient
by itself. Run the command on the Server host, or in its authorized service
context for a container. If the deployment cannot establish the protected
endpoint, keep administration unavailable. Windows Operator clients connect
to the normal HTTPS listener.

The Server binds the local operation to its configured bootstrap
authority and selected deployment. Bootstrap material stays in protected
Server configuration and is never given to the requesting CLI, included in
a command line or environment variable, or accepted by ordinary HTTP or
Connect routes. Keep credentials out of output and logs. The local command
uses the existing enrollment authority operations in the running Server and
the existing Storage writer. It does not write the database directly or
start a second writer. The transport and command spelling are implementation
choices subject to the local-only contract. Do not add an administrator
account database or a separate enrollment registry.

A requester starts registration and shows the code and verification phrase
as today. The administrator locally reviews the exact origin and requested
effects, checks the live verification phrase, and explicitly approves.
Reuse the same attempt, handle, status, cancellation, repeat-confirmation
and lost-response rules as the HTTPS enrollment flow. The bootstrap
authority itself cannot be created, changed, or removed with an enrolled
Client. Those changes belong to protected Server administration.

| Operation and target | Server administrator, local bootstrap | Enrolled Operator, matching origin | Worker or Member bearer |
| --- | --- | --- | --- |
| Preview, Decide (approve or deny), ApprovalStatus, CancelByOperator for a Worker-only attempt | Allow | Allow | Reject |
| The same four operations for a Client-only or combined attempt, including the first Operator, further Operators, and recovery after losing all Operator credentials | Allow | Reject | Reject |
| Revoke a specific enrolled Client credential by credential ID | Allow | Allow | Reject |
| Revoke a specific enrolled Worker by Node ID | Allow | Allow | Reject |
| Withdraw or rotate bootstrap authority, or administer Operator authority as a whole | Allow | Reject | Reject |
| Reset the enrollment registry after restoring a backup | Allow in recovery mode | Reject | Reject |
| Ordinary authenticated API | Reject | Existing Operator scope | Existing Worker or Member scope only |

Client revocation means invalidating one identified enrolled Client
credential, which may be the holder's only means of acting as an Operator.
It confers no power to enroll a replacement Operator, change the
deployment's Operator authority, or revoke credentials in bulk. Revoke
operations retain their existing target and retry semantics. A local
`operator forget` affects local selection only.

Determine the scope from the stored attempt for **each** administrative
operation, including status and cancellation. An attempt that contains a
Client scope is privileged even if the request mentions only its Worker
effect. Match the canonical origin and the existing handle and authority
binding. Reconfirm the registered approver's live authority in the same
decision boundary as the affected operation, including concurrent
revocation. Unknown or unauthorized attempts disclose no protected
details and cause no mutation. Requester Poll, Resume, Complete, and
requester Cancel keep their existing proof-based authority. A previous
approval cannot bypass the existing activation and revocation checks.

Recover ordinary credential loss by approving a fresh Client enrollment
locally and revoking the lost credential as appropriate. Preserve the
Ledger and unrelated active registrations. Use registry reset only for
the existing backup-recovery contract. In recovery mode, use the
server-local reset operation, preserve the existing fresh-authority
and completed-reset retry rules, and keep ordinary API unavailable until
recovery has completed and the Server is restarted in normal mode.

### Windows Client and combined enrollment

Reuse the Worker Credential Manager implementation and Local persistence
for Windows Client credentials, with the existing canonical-origin, scope,
and staging key separation. Reuse the protected LocalAppData pending store
and the registration locks. At Complete preflight, verify that the required
stores can save and reselect the candidates without replacing active
credentials. After Complete, verify the issued credentials, publish and
reread them with their effective origins, then clear the pending record.
Resume the same attempt across either store or origin-write failure. A
combined enrollment keeps its one Complete and verifies both scopes before
clearing pending. Preserve the existing user-owned protected storage on
macOS and Linux. Windows has no file fallback for an active Client bearer.

Use the exact-origin protected private CA for registration, approval, and
ordinary commands. The public roots path remains available when there is
no provisioned CA for that origin. A matching unusable CA fails without
connecting. Keep Worker and Client selection distinct. Windows Client
storage is independent of Windows Member observation and seating.

## 2. Move normal use and verification to enrolled credentials

Select a stored Client credential for the resolved origin when the
invocation explicitly acts as an Operator. This also works with redirected
standard streams and JSON, without reading a credential from stdin or
changing Member selection. Interactive registration still requires a
terminal. `config explain` reports the stored source without exposing a
credential. Keep local forget, same-origin Worker replacement and recovery,
and intentional server-side revocation. Point setup and the picker to
registration, retain setup's local-only noninteractive mode, and keep
registration consent explicit.

At cutover, an invocation that would select an Operator credential or
start enrollment and sees `AZAMI_TOKEN` set returns a typed, non-retryable
migration diagnostic before selecting any credentials, reading input,
sending an RPC, or changing protected state. This includes an empty value.
The diagnostic never renders the value. Give the user the action to unset
it and the command to enroll or use the enrolled account. Read-only help,
version, and bundled skills keep working. Configuration explanation can
show the migration diagnostic in place of a misleading credential source.

Use a short localhost HTTPS tutorial with a disposable SQLite Ledger,
a certificate valid for localhost and the existing exact-origin trust
import. A local administrator approves the first Operator. That Operator
can then approve a Worker-only request, start the Worker, and use the saved
credentials. The separate-origin cutover uses an isolated new client
profile where needed, preserving the prior credential store and Worker
origin for rollback. Same-origin replace/recover remain available for
enrollments on the fresh Ledger. The prior deployment retains its Node IDs.

Move CI and test fixtures off manual credential transfer. Keep at least
one HTTPS run over the actual approval and enrollment path through a
successful ordinary authenticated operation. Reuse normal enrollment
fixtures for focused tests. Do not add a production bypass, hidden
credential flag, or test-only environment override to the production CLI.

## 3. Retire the old interfaces at the fresh-Ledger release

Remove legacy Worker pairing issuance and redemption, its capability and
TTL, and static Worker authentication. Move fresh discovery onto the
code-enrollment and generation contracts before dropping the legacy
capability. Verify anonymous discovery and Windows foreground connect.
Remove `operator save`, manual credential stdin, `AZAMI_TOKEN` selection
and its source, and ordinary API authentication with bootstrap material.
Code and phrase prompts, current server-origin settings, protected trust,
and saved-scope credentials remain.

Accept only current short rebind references for execution and recorded
result lookup. Remove the `rebind-v1-…` and `rebind-owner-v1-…` decoders and
the old result-intent reconstruction. Keep the existing replay and
authority fences, including current results after the preview reference
expires. Never synthesize a new short reference for a legacy command.
The removed format is not supported on the new Ledger. Historical
outcomes remain accessible using the preserved deployment where supported.

Coordinate with the Ledger baseline refresh. First land the authority and
storage prerequisites and move callers and fixtures. Then integrate the
baseline and retire the old runtime paths in the same coordinated release
candidate. Exchange the final schema requirements with the baseline change
before fixing its migration set. Qualify both SQLite and PostgreSQL from
empty storage with matching binaries. Preserve the enrollment registry,
registered credentials, short-reference tables and command replay fences
in the new baseline. Do not rewrite migrations or drop credentials from
an existing Ledger on startup. Each development Ledger replacement still
requires its own reuse or fresh-destination decision.

The normal OpenSpec archive prerequisites still apply. Reconcile the
retired pairing and manual-credential requirements in the pending
`trust-private-network-certificates`, `save-operator-credential`,
`add-shared-config`, and `support-native-windows-worker` changes when
integrating them. Do not activate their superseded requirements in the
cutover baseline. Preserve historical records. The release uses the
single exception recorded in ADR 0003. Roll back by restoring the prior
Ledger, matching artifacts, configuration, and needed credential stores
as a set.
