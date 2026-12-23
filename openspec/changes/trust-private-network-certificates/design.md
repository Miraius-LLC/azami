> This design records the approval-code implementation before the
> v0.0.3 cutover. The active authority, discovery, and retirement decisions
> are specified in [code-only enrollment](../use-code-enrollment-only/design.md)
> and the requirements in this change.

# Design

## Scope

The [proposal](proposal.md#what-changes) defines the two deliveries.
This design uses existing verified HTTPS and deployment Operator authority
to register a Client, a Worker, or both with one approval. Interactive
setup can continue into the same registration workflow. This gives multi-machine deployments
a common onboarding path while leaving workload movement and cluster
management to later work. [Research and current setup inventory](../../../docs/research/operator-code-authentication.md)

## Local setup

After binary installation or package upgrade, `azami setup` detects
the OS, service manager, PATH and available Claude Code, Codex and Herdr
integrations. It invokes the applicable owned installers in dependency
order and reports each result:

| Component | Existing operation |
| --- | --- |
| Receipt hooks and role skills | `azami hooks install` and `azami skills install` |
| Herdr picker, when selected | Herdr's supported manifest install/link and explicit enablement |
| Worker service | `azami worker install` where its preconditions are satisfied |

Use each installer's ownership, consent and compatibility rules.
A compatible already managed Worker uses the
[existing activation path](../converge-local-installations/design.md).
Prepare local components before registration if their installer can do so.
When the service installer needs enrollment first, run the existing
service operation at the end of Worker registration with the selected
account and endpoint. If it fails, keep the saved enrollment and point
to the standalone command. Users may also run the installers individually
and register without running setup.

**Mode and scope.** Without `--yes` (`-y`), setup requires terminal stdin and a
terminal for the checklist. Show the available skills and hooks grouped
under each detected provider, then the available plugins and the Worker
service's automatic-start option where applicable. Start with every
visible item checked. Up and Down move between items and Space toggles a
checkbox. Enter opens a review screen that shows which components will
be installed and which preferences will be written to `config.toml`.
Enter on that screen submits the plan. Only then write the confirmed
preferences and invoke existing installers in dependency order. Backspace
returns from the review to editing with the same choices. Esc or Ctrl-C
on either screen discards the plan without changes. The selected
Herdr row authorizes enabling that plugin on submission. Forward the
confirmed selection through each installer and preserve its remaining
consent and ownership checks.
Without those terminals, report the applicable explicit invocation and
exit before mutation. With `--yes`, show and apply the detected or narrowed
plan without prompts, even when invoked from a TTY. This is consent to
the setup plan only. Forward consent through each installer's supported
interface. Existing checks for ownership, unsafe replacement, explicit
plugin enablement, and provider hook trust still apply. If a component
needs consent that cannot be supplied, report it with its standalone
command and continue with independent components.

Use `--agent codex` or `--agent claude` to narrow the plan to that
provider's hooks and skills through the existing provider selection
rules. This filter works in either mode and does not imply consent.
It does not select the other provider, picker, or Worker service. Report
a missing or unsupported selected provider rather than falling back to
all detected providers.

**Optional registration.** After reporting local installation outcomes,
interactive setup offers to register a missing role for the intended
Server. Use the existing origin selection, verified TLS, and credential
resolution for the requested roles. Keep credentials that already work
at that origin. If both roles need registration, present combined as an
explicit choice alongside the eligible single-role choices. Once accepted,
invoke the same terminal flow as `azami login SERVER`,
`azami worker join SERVER --code`, or `azami login SERVER --with-worker`. The
existing approver still confirms the requested scopes. A Worker service
installation deferred until enrollment runs inside setup only when the
person selected it.

The offer remains available after a component failure when enrollment
preconditions hold. Declining, cancelling, or failing registration
preserves installed components and reports the applicable standalone
registration command or its resume guidance. Non-interactive setup
prints the applicable standalone command for any outstanding registration.
`--yes` applies only to the local installation plan.
Both modes check for HTTPS before inspecting enrollment. For loopback HTTP,
setup directs the user to the [local trial pairing procedure](../../../docs/getting-started.md#try-a-local-sqlite-server).

**Presentation.** Use the shared
[CLI presentation language resolver](../../../docs/conventions/cli.md#cli-presentation-language)
for all interactive setup text, including checklist labels, controls,
and component results. Use its English and Japanese messages and its
existing preference and fallback rules. Use the
[CLI JSON contract](../../../docs/conventions/cli.md#json-output) for
non-interactive JSON results and diagnostics, with stable field names,
identifiers and English diagnostic text across languages.

Put the language field first on the interactive checklist, initialized
from that same resolver. Tab or either horizontal arrow switches between
Japanese and English and redraws the screen in that language. The final
submission applies the selected language for the rest of the invocation
and saves a changed value to the existing user configuration's top-level `lang`.
Use the standard config path and atomic write; preserve the other
settings and comments. Esc leaves the file alone. An explicit `--lang`
or `--yes` skips this field and its write.

**Machine preferences.** Keep editable preferences in an ordered list at
the start of the checklist, with the initial and selected values in
memory. Each field resolves its initial value from the existing user
setting and its established defaults. Language uses the shared CLI
resolver described above. On final submission, each changed field uses the
configuration layer's existing write path. Escape discards the edits.
With `--yes`, setup bypasses preference editing and persistence. The user
configuration remains the only source of stored preferences. Language
is the only editable field in this delivery.

Component selection and results live in the invocation. Preserve installer-owned
configuration. Optional failures do not stop other installers; return
the failed step and its individual retry command. Same-build repeats
use the installers' no-write behavior. Setup does not track cross-component
progress, duplicate manifests or build identities, or acquire a separate
cross-component lock.

Installation is the update path for local integrations. After
`brew upgrade azami`, rerun setup or an individual installer.
[CLI conventions](../../../docs/conventions/cli.md#installation-and-updates)
keep binary acquisition with the package channel. The
[stable update TODO](../../../TODO.md) remains open: it requires hooks
and skills to converge without a user command, beyond this explicit setup.

**Component diagnostics.** Check available providers and their readable
local state before showing the checklist. If a check fails, keep the
component visible with the cause and prevent selection. Use the read-only
Herdr executable probe before confirmation and read the plugin registry
only when applying the plan because Herdr may create its registry lock
during offline lookup. Installation errors carry the existing typed
diagnostic, failed operation, target when known, and the standalone next
command. Keep independent successes and return one failed setup result if
any component check or installation fails.

### Setup arguments

The [installer comparison](../../../docs/research/operator-code-authentication.md#setup-argument-precedents)
covers consent flags, TTY and CI detection, component selection, and previews.

Keep the [short setup command and existing CLI conventions](../../../docs/conventions/cli.md#installation-and-updates).
Use `--yes` in docs and scripts, with `-y` as its short form.
One flag expresses consent to apply the detected plan. A separate
`--non-interactive` switch or environment variable would leave callers
with two ways to request the same operation. TTY detection controls
whether a person can review the plan. `CI`, redirected streams, and
`--json` convey no consent. In CI, pass `--yes` explicitly.

Keep `--agent` as the setup filter and use the individual installers
for component-specific scripting. The interactive checklist already covers
arbitrary subsets. Defer `--with` / `--without` until scripting needs a
subset that the existing provider filter and component commands cannot
express conveniently.

Interactive setup already shows applicable components before the person
chooses what to install, so defer a separate preview flag. If automation needs a
read-only preview, prefer `--dry-run` over `--plan`: show the same
detected or filtered plan without calling the installers or promising
their exact changes. No saved plan is needed.

## Decisions

### 1.1. Review the code and the endpoint binding

For an already verified connection, derive 10 uniformly distributed
Crockford Base32 symbols (50 bits) from a keyed function and random nonce.
Display two groups of five. The code is valid for five minutes and has a
separate 256-bit requester secret. Normalize
the permitted spelling before lookup. Use a keyed code index with a key
outside the database and a unique active reservation per deployment,
including across admitted origins. A collision retries with a fresh random
nonce up to four total draws in the creation transaction. On exhaustion
return a typed retryable failure without assigning a duplicate code or
resetting the caller's budget. Rotation of the code-index key invalidates
unapproved codes. Existing proof-bound approvals are unaffected.
A TLS Server with a deployment Operator generates a 32-byte key in memory
at every startup unless the deployment supplies an explicit key. The
Ledger stores the key ID. A requester who proves ownership of an expired
unapproved attempt receives `Expired` and can start a new registration.

Use one enrollment admission implementation backed by the existing
registry, writer fence and database time. Evaluate the following
limits in that path, across Server instances and restarts. Use the
transport peer or authenticated proxy as the source. The limits are
deployment defaults, with no machine-level tuning or separate counters
for totals already represented by the registry.

| Operation | Ceiling |
| --- | --- |
| Start | 3/min per source, 30/min per deployment, 4 pending per source, 48 pending per deployment |
| Preview and approval decisions | 10/min per approver and 60/min per deployment |
| Failed code or phrase lookup | 5 per five minutes per approver and 30 per five minutes per deployment |
| Poll and invalid or unknown requester proof | 30/min per source, 240/min per deployment; poll at least 5 seconds apart, adding 5 seconds on slow-down |
| Valid-proof resume and completion | 12/min per approved attempt in its own budget |
| Approved and incomplete | 16 per deployment; the total live capacity is the sum of the pending and approved capacities |

Use cheap input bounds and an indexed lookup to classify proof.
Back off without revealing which lookup check failed or creating state
for unknown proof. On exhaustion report capacity and earliest retry
through existing diagnostics, and allow cancellation of an identified
attempt by its requester or administrator. Keep manual revocation for a
selected registration. Use the existing diagnostic and management surfaces
for these actions. Keep ordinary credential use outside enrollment admission. [RFC 8628](https://www.rfc-editor.org/rfc/rfc8628.html#section-5)

### 1.2. Share the approval flow and preserve credential scope

A new Client runs `azami login <server>`. A Worker runs
`azami worker join <server>`. Both start the same Server-owned attempt
and display a code. The approving terminal runs `azami approve` with
prompted code entry. Select one exact canonical HTTPS origin (including
port) from an explicit argument or the single resolved configured origin
before authentication. With multiple possible origins and no unambiguous
selection, require an origin choice. Show the selected origin before
entering the code. Never discover an origin from the code, search other
profiles, follow a redirect, or fall back to another credential or origin.

Preview shows origin, expiry, unverified device label, and each requested
effect. For combined approval show **Register Worker Node** (including
the allocated Node ID or verified existing Node) and **Grant Operator
Team management authority** as separate effects. Show that the issued
credential has no enrollment administration.

Show the expected verification phrase only on the initiating terminal.
The public request ID, code and preview cannot derive or retrieve it.
Derive the phrase with the existing deployment-held key under a purpose
distinct from the approval code, and return it only to the proven
requester. Require the approver to read the phrase from the live screen
they control or have independently verified, enter it at the approval
prompt, review the effects, and give a separate default-No confirmation.
Preview, validation errors, and diagnostics never reveal the expected
phrase. The Server checks the submitted phrase with the exact attempt,
origin, approver, scopes and deadline on commit. A wrong phrase counts
against the failed-lookup budget. The Server checks the value; it
cannot attest which screen the approver saw.
[RFC 8628, section 5.4](https://www.rfc-editor.org/rfc/rfc8628.html#section-5.4)

- **Client:** Enroll a distinct installation credential for the existing
  deployment Operator and expose its public ID for expiry and revocation.
  Keep Team ownership tied to the Operator principal. Reuse the exact-origin
  `CredentialStore::save_client` path used by `azami operator save`. Confirm
  the saved credential is selected before activation and serialize changes
  to the origin's local slot. Use the OS keyring first and the existing
  owner-only protected file when safe. On macOS, `-25308` on Add after a
  missing-item lookup can fall back. Open, Find, Update and uncertain writes
  remain actionable errors. An existing keyring entry that may win after
  access returns must not be silently bypassed. A confirmed server-side
  grant alone is insufficient for a success message.
- **Worker:** Grant only Worker scope and use the existing protected
  Worker credential and origin store. Preserve enrolled Node identity on
  restart. During explicit re-pairing, verify continuity before replacing
  the credential, preserve that Node, and revoke the old credential only
  after successful replacement. Worker activation and subsequent service
  operation do not depend on an Operator terminal or keyring.

Require a terminal for the short-code initiation and CLI approval prompts.
After enrollment, preserve the current terminal-stdin restriction on
implicit saved Operator token lookup. Explicit input where supported and
`AZAMI_TOKEN` retain precedence. Login sends neither and reports an
override before writing local credentials. Preserve the existing
explicit-input Worker pairing and join route during the compatibility
window below. A refused or unverifiable short-code attempt must not
silently fall back to a different trust or authorization route.

### 1.2b. Approve a combined setup once

Proposed entry point: `azami login <server> --with-worker`. Explicitly
request both scopes in one immutable attempt. Plain login is Operator only,
and join is Worker only. The first release offers combined setup only
when the same OS account intentionally owns both supported stores. Use
separate enrollment for different accounts until there is a verified
handoff design. Separate store formats under one UID do not enforce OS
isolation. A process with equivalent OS access may read or use both
stores. TTY gates accidental CLI use, not OS access. Use a separate OS
account for a Worker that must not have access to Operator authority.
Worker-only is the default for dedicated Worker machines.

### Commitments, local persistence, and recovery

- Before Start, the initiating CLI generates and protects a 256-bit
  random requester secret `R`. Each receiving scope handler independently
  generates its own high-entropy candidate bearer and keeps it in an
  owner-only pending slot, separate from the active slot. The Client
  handler never hands its bearer to the Worker service. Persist these
  pending records before Start so a lost reply does not lose the secrets.
- The Server stores a digest of `R` and separate high-entropy bearer
  commitments bound to the registry, canonical origin, immutable attempt
  identity and scope. Canonicalize the commitment format with explicit
  purpose labels for requester and bearer proofs. Use the existing digest
  of the exact bearer bytes as the deployment-wide equality key, separate
  from scope-bound commitments. Reserve that key under the existing
  registry writer transaction. Check against parallel attempts, registered
  credentials and retained revocations, both configured static token
  hashes, and Worker credentials issued by legacy pairing. Existing
  issuance and rotation paths check the same key before committing.
  Configuration loading and replacement must reject conflicting static
  hashes before admission. A retry of the original attempt keeps its
  own reservation. Reject ambiguous matches with no fallback to another
  authority. Store only digests, state, and public credential IDs.
  It never generates or returns a clear bearer. An idempotency key
  tied to the same `R` and commitments lets Start recover the same public
  attempt and code after a lost response while pending. A protected
  deterministic keyed derivation of the code from server-held key and
  attempt metadata allows this replay without storing the clear code.
  After consumption the code is neither returned nor accepted again.
- The resume proof is the original `R`, presented over verified HTTPS
  with the exact attempt ID or original Start key. It authorizes status,
  same-attempt retry and cancellation. It cannot substitute for a
  candidate proof or authenticate ordinary commands.
- After approval, each local scope handler verifies two things while
  preserving any working active entry. Its candidate is durably staged in
  the protected store, and the ordinary resolver at the effective
  canonical origin will select that exact candidate once promoted. Check
  selection locally against the current invocation and saved-store
  precedence, including environment overrides and a keyring entry that
  could shadow a fallback file. A different origin, a higher-priority
  credential, or unconfirmed selection stops completion. After checking
  both conditions for every requested scope, the CLI sends one Complete
  RPC with `R` and the independent candidate proofs. In one registry transaction, verify all proofs,
  immutable intent, current authority and expiry, then activate all
  requested credentials or none. The Server checks proof possession;
  store selection remains a local check. A partial save makes no
  completion write. An identical retry returns the current outcome and
  original public IDs. Promote staged entries locally after confirmed
  activation and keep enough local state to finish promotion after a crash.
- An approved attempt has up to 24 hours from approval to complete and
  recover by `R`; retries
  do not extend that deadline. After the window a committed credential
  can be verified over normal authenticated status; do not start a new
  enrollment on uncertainty. Expiry closes operations authorized by
  `R` and releases **unactivated** reservations on the Server. It does not
  delete a staged bearer locally unless the authoritative Server confirms
  it was never active, was cancelled before activation, or was revoked.
  Keep an active or indeterminate candidate protected until verified and
  promoted, even after a restart or after the other scope has been
  promoted. Discard the requester proof when no longer needed, retaining
  the exact origin and public IDs to resolve each staged bearer. For a
  Keychain error, use the existing safe Add
  fallback when it applies, otherwise repair storage and explicitly
  resume the same attempt in the window.

#### Durable state transitions

| State and event | Transaction and resulting state | Recovery and authority |
| --- | --- | --- |
| Start, duplicate Start or lost Start response | Store one **pending** attempt and reserve its unique code. Same Start key, proof and commitments return the same pending attempt. A changed intent conflicts. | Retry with preserved local secrets. Code is visible only while pending and unexpired. |
| Pending approval, refusal, cancellation or expiry | First eligible commit wins under the registry writer fence. Check database time before every transition; at or beyond expiry commit **expired** rather than granting. Confirm consumes the code and becomes **approved**; denial or cancellation consumes it and is terminal. | Review only the exact attempt. A lost confirm response is a status lookup via the same authenticated approval handle, or via `R` on the initiating terminal. Consumed code alone cannot resume the attempt. |
| Approved, Complete races with cancel, expiry or revocation | Under the writer fence verify all required proofs and current authority, then move directly to **active**. Cancellation, expiry or revocation first closes the attempt. | Partial saves or invalid proofs leave no partial approval state. An identical completion retry returns current status; cancellation after activation requires explicit revocation. |
| Active, response lost or local promotion interrupted | Keep only the original commitments and public IDs. Resolve the same outcome without issuing a new bearer or Node. | Resume with `R` within the window, or verify each preserved candidate afterward. Keep any unresolved candidate even if the other scope is already promoted. A revoked credential fails its own authentication check. Replaying the attempt cannot reactivate it. |
| Any recoverable state, ordinary Server restart | Reload durable attempt state, budgets, expiry, decisions and revocations. Re-evaluate deadlines and current authority before work. | Server restart does not reopen a code, reset budgets, or extend expiry. A stale restore uses the recovery gate below. |
| Rotation or Node replacement with concurrent operations | At most one successor intent per active credential or binding. Confirm under the same fence, keep the predecessor until activation, and fence the prior generation on success. Revocation serializes before or after activation and applies to the stable installation or Node. | Identical retry recovers the same successor status. A distinct conflicting intent is rejected. Prove existing Node control on verified TLS or obtain explicit approval of the exact replacement Node. |

### Unit 1 wire contract

Use `azami.v1.CodeEnrollmentService` when the Server advertises
`auth.code-enrollment`. The client offers this identifier and
`auth.enrollment` on an anonymous handshake. The old identifier lets
preceding Servers answer that handshake, while only the new identifier
allows code enrollment. Advertise the new identifier on the Server
only after the handlers are ready. An unsupported capability is distinct
from TLS, handshake, and approval errors. Neither enrollment route invokes
the other. The existing `EnrollmentService.Enroll` stays intact.

| RPC | Authority and payload |
| --- | --- |
| `Start` | Client-generated `start_id`, the exact 32-byte requester proof, one SHA-256 digest of the exact bearer bytes per requested scope, and optional device label and replacement Node ID. An existing Worker bearer is optional for explicit Node continuity. The original response or a pending replay can return the code and phrase to the proven requester. |
| `Poll`, `Resume` | Select the exact attempt by public attempt ID or original Start ID and present the requester proof. Poll uses the pending lookup budget. Resume gives a valid approved requester access to its separate budget. |
| `Preview`, `Decide`, `ApprovalStatus` | Deployment Operator bearer. Preview takes the code and returns an approval handle, origin, expiry, device label and requested effects. A Client effect grants Team management and carries no enrollment administration. Decide takes that handle and the explicit decision, with the entered phrase for approval. Use the handle to resolve a lost decision response. |
| `Complete` | Present the requester proof and one exact candidate bearer per immutable scope in a single call. Persist scope-bound commitments on the Server and use the unbound SHA-256 bearer digest for equality checks across credential sources. Successful responses carry only public state and IDs. |
| `Cancel`, `CancelByOperator` | The requester selects the attempt with its proof. The authenticated deployment Operator selects it by public attempt ID. |

The wire identifies the origin using its canonical HTTPS serialization
with any nondefault port, without a trailing slash. The shared client
pins the origin and returns the confirmed effects. Scope and authority are
still verified at the Server before every operation. Refusals carry a
typed code and an optional delay in milliseconds, with no user-supplied
values. If Start, Decide, or Complete returns without a usable outcome or
known attempt state, report an unknown write outcome. Recover Start with
the original `start_id` and requester proof, Decide with the original
approval handle, and Complete with Resume using the original attempt
selector and requester proof. Keep the existing staged bearers and stay on
the short-code flow. Resume with the matching proof can confirm that an
approved attempt expired without activation. An absent attempt or rejected
proof does not establish expiry, so the requester retains its candidates
while completion remains unknown.

An attempt's `Active` state records historical atomic completion across
all requested scopes. Independent revocation leaves that state intact.
Before promoting each staged candidate, confirm its scope and public IDs
against the completed effects and authenticate with that exact candidate
at the recorded origin. For Client, require a successful standard
authenticated Client handshake. For Worker, inspect the enrollment using
the candidate Worker bearer and require its Node ID to match the effect.
Promote each verified candidate independently and retain unresolved staged
candidates for reconciliation.

### Upgrade an existing deployment

Keep configured static Client and Worker token hashes valid with their
v0.0.2 permissions. Treat the existing Client token as the single
deployment Operator. An existing deployment skips first-Operator
bootstrap and clients and Workers can continue without re-pairing.
Preserve existing Run ownership.

### Retire pre-issued Worker pairing in two releases

Follow [ADR 0003](../../../docs/adr/0003-protocol-transport-and-auth.md#rpc-and-request-retirement).
Use relative release names until the rollout is scheduled.

| Release | CLI and Server behavior |
| --- | --- |
| **N — switch the default** | Ship the capability-gated short-code flow for `azami login <server>` and interactive `azami worker join <server>`. When the capability is present, guide the user to the code path by default. Keep the existing explicit-input path, `azami worker pairing`, and both Server steps (issue and redeem) callable for preceding CLIs, active pairing inputs, and documented automation. Keep the old input's original expiry, origin and scope checks. On an older Server, report capability absence and offer the explicit legacy path. A failed approval, handshake, or TLS check never triggers automatic fallback. Document how to migrate scripts and where still-required unattended enrollment blocks removal. |
| **N+1 — remove the old grant** | After Servers, Workers and CLIs in the supported rollout are on N and older clients have passed out of the compatibility window, stop issuing pre-issued inputs, then let outstanding inputs expire or revoke them deliberately. Remove the issuance and redemption paths only after the exit checks below. Remove the compatibility option and old instructions. A request to a retired path receives a permanent unsupported diagnostic and guidance to use the code flow. Already enrolled credentials, Node reservations used by active Workers, trust configuration, and Team ownership survive. |

Before removal, exercise the preceding and current real CLI/Worker builds
against the N Server, including Server-first replacement, legacy issuance
and redemption, new approval, and reconnect of an already enrolled
Worker. Confirm supported operators have a bootstrap, recovery and
rotation path and that any supported automation still relying on
pre-issued input has migrated to a supported route. Keep the old
Server paths callable if this check or the outstanding-input check
is incomplete. In N+1 verify the in-window N CLI can still enroll
through the new flow and that old attempts fail permanently while
startup and drain retain their transient behavior. Record the tested
revisions and the removal decision.

This transition covers old **enrollment issuance and redemption**. The
static Operator bootstrap and recovery credential and explicit
`AZAMI_TOKEN` path are separate compatibility contracts. `operator save`
remains a manual recovery route, and its retirement, if pursued, requires
its own migration plan. Preserve Worker reconnect, revoke and recover
outside this transition. Server-local `first-code` is a separate
bootstrap operation with its own review.

### Preserve credentials across upgrades and Server replacement

Keep the Operator keyring entry and protected fallback and the Worker's
protected credential, origin and Node binding outside the binary and
package paths. Reinstall or update a binary without touching these
stores. On an already enrolled machine, verify the existing credentials
and use the Worker recovery path to restore local origin wiring if
needed before offering registration. Preserve enrollment records,
revocation state, and trusted endpoint identity across a supported Server
replacement with a verified, approved Ledger reuse or continuity
procedure. A fresh-Ledger cutover still follows the existing cutover
contract. An empty or stale restored registry must not silently accept
previous credentials or resurrect revoked credentials.

Do not rotate a credential merely because a version changes. When the
Server policy requires rotation, use possession of the current active
credential to request a successor for the same origin, scope, and public
installation or Node identity. A Worker can renew using Worker authority
on explicit renewal. Operator renewal uses the human's existing approved
credential in a terminal and preserves the TTY boundary. Neither
operation grants or expands scope. Keep the old credential valid until
the Server transaction activates the confirmed successor and retires the
old one. Replay of the same authenticated rotation intent resolves the
same successor. An unrelated use of a retired credential is rejected and
can produce a secret-free replay diagnostic. Keep revocation available
throughout renewal. Apply these scope and replay principles without
assuming OAuth interoperability. [RFC 9700, section 4.14](https://www.rfc-editor.org/rfc/rfc9700.html#section-4.14)
A changed origin, expired or revoked credential, or lost local secrets
and resume proof can require new approval.

### Enrollment authority, loss and revocation

| Principal | Operational authority | Enrollment administration in the first release |
| --- | --- | --- |
| Configured deployment Operator (static credential) | Existing Operator authority | Approve either scope, revoke registrations, cancel relevant attempts, and use the existing legacy pairing management path. |
| Enrolled Client credential | Existing Operator Team principal and ownership | Use and rotate its own credential. No approval, revocation of other registrations, or access to legacy pairing issue/revoke routes. |
| Worker credential | Its own Node and connection generation | Use and rotate its own credential. No approval or administration. |
| Member credential or Team ownership alone | Existing seated or ownership authority | No approval or administration by virtue of the seat or ownership. |

Authentication retains the matched credential's provenance and management
authority separately from the Team principal. Check that authority in
each enrollment administration handler, including legacy issue and revoke
routes. A shared Team principal never confers enrollment administration.

Record the approving authority ID and its current generation with the
attempt and activated registration. Replacing or revoking that authority
invalidates all its unactivated approvals and in-flight activation. Already
active grants are independent and survive routine bootstrap rotation. For
a lost machine, the deployment administrator revokes each affected stable
installation or Node ID from a trusted terminal, including both IDs if
combined and both scopes may be exposed. Revoking one scope does not grant
or silently revoke the other. Revoking a registration invalidates all
its current and staged credential generations and aborts pending renewal
or replacement for that identity. Fence new Worker work on a revoked
generation and end its live connection through the existing Worker
revocation path. Existing committed Ledger work remains.

If the bootstrap Operator was lost or compromised, use administrator
recovery to replace its configured digest and invalidate its old authority
generation. Inspect the audit's approval lineage and revoke affected
active registrations and outstanding rotations. If the affected set cannot
be established, suspend enrollment-derived access and reconcile the entire
registry before restoring it. An active grant approved by a compromised
authority is not made safe by rotating the approver's token alone.

#### Planned replacement and backup recovery

A planned replacement may reuse the verified final registry. Recovery from
an earlier backup requires the
[enrollment recovery gate](specs/central-server-deployment/spec.md#requirement-close-enrollment-authority-during-backup-recovery).
The registry work will document how to reset restored authority before deployment.

### First-release trust

Use verified HTTPS with platform or already provisioned CA trust for
the exact origin. Keep existing loopback behavior for other commands.
Software version changes do not replace credentials. Verified trust
repair may preserve credentials at the same origin when registry
continuity is established. Tentative TLS, browser approval, first-code,
unattended bulk enrollment, cluster management and a generic update
command are separate follow-ups.
