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

On Linux and macOS, the running Server binds a Unix-domain socket in a
per-deployment runtime directory owned by its effective UID and accessible
only to that UID. The administrative command connects locally as that
same UID. Verify the peer UID on both ends using the OS. The disk
directory and socket checks reject symlinks and unsafe owner or mode
rather than following a replacement. The service account and all
processes running under its UID share this authority. Deployments that
need isolation from each other's service accounts use different UIDs.
Unix group membership, a loopback TCP connection, and possession of a
bearer are insufficient.

The command selects the intended deployment's protected runtime
directory and canonical public HTTPS origin from its deployment
configuration. At startup the Server publishes its selected deployment
and origin with a fresh instance identifier in the protected runtime
directory. The command checks the serving UID, socket identity, instance
identifier, and selected deployment and origin against that record on
the connection used for the decision. Recheck them on reconnect.
The Server uses its configured public origin, never a request header or
an operator-supplied override, to match the attempt and decision handle.
A stale or replaced endpoint, a different Server in the same host, an
origin mismatch, or missing identity fails before preview or mutation.
Never discover a replacement admin endpoint by probing the public API.

The Linux release container runs Server and administrative commands as
the existing service UID (10001 in the release image), in the same
container and private writable runtime directory. Use an authorized
container exec as that UID. Keep the runtime directory separate from
read-only config and TLS mounts. Do not publish a management port or
share the socket across containers. Windows is a client platform for
this change and has no local administrator endpoint.

If a configured Server cannot establish the socket, peer verification,
or the protected instance record, startup fails before Ready and shows
how to fix the local endpoint. Close any partially initialized listener.
A refused local invocation performs no mutation. The admin endpoint
runs the existing enrollment authority operations through the existing
Storage writer. Bootstrap material stays in protected Server configuration
and is never passed to the management CLI, its arguments, environment,
or logs. No second writer or administrator registry is needed.

### Authority during the transition

Stage 1 separates the existing static Client API credential from the
local administration authority. Keep that static credential's legacy
ordinary API and pairing access only during the transition. It cannot
approve or inspect enrollment, perform code-enrollment revocation or
reset, or authenticate to the local endpoint. The local authority
cannot authenticate to the public API. Stage 2 moves the remaining
callers away from the static credential. Stage 3 removes that credential's
ordinary API and pairing access and rejects its configuration and wire
inputs. A former static token never grants local administrator authority.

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
| Read the status of or revoke a Client by credential ID at the selected origin | Allow | Reject | Reject |
| Revoke the exact Client credential presented on this call | Allow by administrative ID selection | Allow for self only | Reject |
| Revoke a specific enrolled Worker by Node ID at the selected origin | Allow | Allow | Reject |
| Withdraw or rotate bootstrap authority, or administer Operator authority as a whole | Allow | Reject | Reject |
| Reset the enrollment registry after restoring a backup | Allow in recovery mode | Reject | Reject |
| Ordinary authenticated API | Reject | Existing Operator scope | Existing Worker or Member scope only |

Keep the authenticated enrollment record identity and canonical origin
through the revocation path. The existing boolean credential check and
shared deployment Operator principal cannot identify a Client for this
operation. A separate credential-scoped authorization path rechecks the
presented credential and its live record in the same writer transaction
as self-revocation. Derive the target from that record. Reject a supplied
other ID, a different origin, a different credential for the same
Operator, or authority revoked before the transaction. No shared
principal or caller-supplied ID can delegate this right. An administrator
alone can select another Client by ID.

Before self-revocation dispatch, resolve the non-secret Client
`credential_id` from the same authenticated enrollment record that will
authorize the write. Use a credential-scoped read of that record if the
selected local credential has no confirmed ID. Hold the selected
credential and origin fixed for the invocation and keep the canonical
origin and ID available for its result. The ID is a reconciliation
reference, never an authorization input. The writer still rechecks the
presented credential, origin and record. A preflight that cannot identify
the record does not dispatch self-revocation.

Self-revocation can remove the caller's only Operator credential. If
the response is lost, report an unknown outcome with the origin and
Client ID in text and JSON. The administrator runs the read-only Client
status operation on the protected local entry for that deployment, using
that origin and ID. Read the matching enrollment row, including revoked
rows, to distinguish active, revoked, and unknown ID. A mismatched
deployment or origin is rejected as such. No Operator bearer is needed.
Report only the reference and current status. Revoked confirms the
credential is inactive without attributing that state to the lost call.
Unknown ID gives no evidence of its outcome. Do not use the revoke write
as a lookup, and do not infer success from a failed retry. Keep Worker
revocation's existing retry semantics. A local `operator forget` affects
local selection only.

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
Keep the existing `azami_enrollment_retired_static` table and its ID
representation for retired bootstrap authorities. Each new reset records
the predecessor bootstrap identifier in the same transaction as the
replacement and registry invalidation. A subsequent reset must reject
all retired bootstrap identifiers, including predecessors from earlier
resets. In the completed-reset state, a matching retry for the current
replacement after a lost reply returns the committed outcome with no
second reset or history change. The new baseline table starts empty.
The cutover removes static Worker writes and checks on this table while
leaving the bootstrap retirement check in place.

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

At cutover, credential-resolving `config explain`, explicitly selected
Operator commands, and enrollment entry points including Worker-only
join reject a present `AZAMI_TOKEN`, including an empty value. Use the
same typed `legacy_operator_token_configured` classification, exit 78,
and `retry_safe: false` in text and JSON before selecting credentials,
reading input, dispatching RPCs, or changing protected state. Display no
value. Guide the caller to unset it and enroll or use the saved account.
An unset variable follows normal selection. Help, version, and offline
skills skip credential resolution and remain available in all three cases.

Use a short localhost HTTPS tutorial with a disposable SQLite Ledger,
a certificate valid for localhost and the existing exact-origin trust
import. A local administrator approves the first Operator. That Operator
can then approve a Worker-only request, start the Worker, and use the saved
credentials. For cutover, default to a separate canonical HTTPS origin
for the new deployment and isolate the profiles' effective configuration,
saved Worker origin, and pending state. Changing a configuration directory
alone does not isolate origin-keyed Keychain or Credential Manager items.
Use the same origin only if a supported store isolation mechanism keeps
both sets of entries distinct. On each affected native store, register
against the candidate, switch back to the preserved deployment and verify
its original Client and Worker selection and a normal authenticated
operation. Restore effective origin, configuration, credential and
pending stores, service definitions and restart policy, matching builds
and Ledger as one unit. Same-origin replacement and recovery within the
new deployment remain available. The prior deployment retains its Node IDs.

Move CI and fixtures off manual credential transfer. In the existing
`server-image-check` path, exercise the actual release Server image and
disposable PostgreSQL 19. Import the private CA for the exact HTTPS origin,
start a real Client-only request, preview it through the local admin
entry, enter the displayed verification phrase and approve explicitly,
then complete and save the credential. Restart the Server against the
same Ledger and run a normal Operator read from a new CLI process with
redirected stdin. Start a Worker-only request, approve it using the saved
Operator after verification, complete it, connect the Worker, and revoke
the Node. Confirm that the revoked Worker cannot reconnect. Retain
separate fresh SQLite acceptance with the existing fixture.

Before retiring an entry, cover the positive and refusal cases in tasks
2.1, 2.3 and 3.3. Run retired configuration checks against isolated startup
attempts and retired credentials or RPCs against the matching running
candidate. Do not add hidden flags or a test-only production credential
path.

## 3. Retire the old interfaces at the fresh-Ledger release

Remove legacy Worker pairing issuance and redemption, its capability and
TTL, and static Worker authentication. Move fresh discovery and Member
exchange rejection classification onto the code-enrollment and
generation contracts before dropping the legacy `auth.enrollment`
capability. Verify anonymous discovery and Windows foreground connect.

Keep authenticated Member exchange with the enrolled Worker as the
normal path. After an authentication rejection, use the same verified
HTTPS origin and existing deadline for an anonymous code-enrollment
discovery handshake, without opening a Worker generation or sending a
replacement credential. Use the advertised capability for the requested
Member exchange, such as `auth.member-credential`, to disambiguate the
failure. A current peer that advertises the required capabilities
preserves the original remote authentication rejection. A peer that
lacks code discovery or the required Member capability is incompatible,
including explicit rejection of anonymous discovery. Keep trust,
transport and deadline failures separately classified. The probe grants
no seat or exchange authority. Neither the valid nor the rejected path
depends on `auth.enrollment` after removal.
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

Coordinate retirement with the Ledger baseline refresh. SQLite and
PostgreSQL each create the current schema and seeds in one transaction
by applying baseline 0001 on an empty destination. Each records one successful baseline migration.
The Server refuses earlier migration histories without modifying their
schema or records. Keep those Ledgers with their matching deployments.

In schema comparison against the disposable preceding chain, allow the
baseline plan's obsolete minimum-generation metadata exclusion, and the
removal of `azami_worker_registrations.pairing_digest` and
`pairing_expires_at_ms`, their dependent constraints and indexes, and
`azami_enrollment_control.static_worker`. Compare the other schema
objects and required seeds. Keep `azami_enrollment_retired_static`
with its bootstrap history, registered Worker bearers and revocation
state, the code-enrollment registry, and current short-reference and
replay structures.
Preserve the selected-schema binding of PostgreSQL's Team name projection
from develop when comparing with the preceding integration chain.

Preserving registered credentials means retaining that schema and
recovering enrollments made on the new Ledger after reopen. Copy no
previous registrations, pending attempts, or command results. Qualify
both databases from empty storage with matching binaries. After Ready,
start the first Client code enrollment at the new HTTPS origin, approve
it through the local administrator, complete it, and verify the saved
Client is selected. Only then run an authenticated Operator read, followed
by Worker enrollment and seating. Readiness alone does not provide
Operator authority. Leave previous migration history and the archived
Ledger intact. Each development Ledger
replacement still requires its own reuse or fresh-destination decision.

The normal OpenSpec archive prerequisites still apply. Reconcile the
retired pairing and manual-credential requirements in the pending
`trust-private-network-certificates`, `save-operator-credential`,
`add-shared-config`, and `support-native-windows-worker` changes when
integrating them. Do not activate their superseded requirements in the
cutover baseline. Preserve historical records. The release uses the
single exception recorded in ADR 0003. Roll back by restoring the prior
Ledger, matching artifacts, effective configuration, credentials and
pending stores, and service wiring as a set.
