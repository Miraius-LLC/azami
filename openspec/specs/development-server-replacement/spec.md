# development-server-replacement Specification

## Purpose

Recover commands and acknowledged Worker hooks across a bounded, approved
development Server replacement while preserving original authorization and identities.

## Requirements

### Requirement: Recover a command within its original deadline

During an approved single-Server development replacement, every Formation
entry SHALL retain the original deadline, authority, target and input.
A write SHALL keep its original Command ID. A possibly dispatched create
or write SHALL reconcile through the recorded-command path. An eligible
write already attempted in this invocation may repeat under the
requirements of settle-unknown-writes. A lookup-only invocation SHALL
remain read-only.

#### Scenario: Resume a read at the original position

- **WHEN** a read fails transiently or loses its reply during preparation, dispatch, or continuation
- **THEN** the client resumes at the same authority, target and first unconfirmed cursor within the original deadline
- **AND** it preserves accepted pages and completed targets, including during a multi-seat read or a pending Result wait

#### Scenario: Retry transient Member credential acquisition before dispatch

- **WHEN** Member credential preparation or exchange returns transient unavailability before command dispatch
- **THEN** the client starts again from preparation within the original deadline for the same Team, Member, pane and session
- **AND** it uses a new proof and preserves any definitive seat or authority refusal
- **AND** a deadline reached while waiting for a Ledger reader or Worker observation retains that reason
- **AND** a write keeps its existing dispatch and reconciliation behavior

#### Scenario: Start a command during replacement

- **WHEN** a seated caller starts a Formation command while the Server listener or the local Worker's target lookup is temporarily unavailable
- **THEN** the client waits for the missing service within the existing preparation deadline before dispatching the original command
- **AND** no retry changes the Command ID or bypasses the caller and placement checks
- **AND** if the Server stays unreachable, the final diagnostic identifies the Server connection

#### Scenario: Administer the local Server during replacement

- **WHEN** a command that adds, lists, deletes or cancels Node registrations on the Server host finds that the selected deployment has no running process, or that its process changed before the request was sent
- **THEN** the command selects the process again within the default preparation deadline of a seated command and sends a change once
- **AND** a Server that is not Ready closes the connection before it names its process, so no request reaches it
- **AND** each page of a listing is also read again within that deadline after its reply is lost
- **AND** a process or file that names another deployment, origin or Ledger is refused without selecting again
- **AND** an approval already reviewed on one process is refused if that process is replaced
- **AND** if no process returns before the deadline, the diagnostic reports that the Server is unavailable and that the command can be retried

#### Scenario: Stop or restart only the running Server

- **WHEN** a stop or restart command cannot reach the process that is running when the command is issued
- **THEN** it does not select another process, and it reports that the Server is unavailable and that the command can be retried
- **AND** it never acts on a process that starts later

#### Scenario: Wait for the invoking agent window to be observed

- **WHEN** the local Worker returns no observation for the invoking agent window
- **THEN** the client may wait for that source within the existing preparation deadline
- **AND** an ordinary shell with no agent context retains its immediate refusal
- **AND** the same window can be reobserved after a conversation change within that deadline
- **AND** a confirmed window or conversation mismatch is still refused

#### Scenario: Reprepare once after a Member credential exchange rejection

- **WHEN** the Member credential exchange rejects the binding without a more specific reason
- **THEN** the client may prepare once more for the same Team, Member, pane and session within the original deadline
- **AND** a fresh proof and current authorization are required before the Server issues a credential
- **AND** a definitive refusal during preparation or the second exchange is returned to the caller

#### Scenario: Resume a pending Task wait after Worker reconnection

- **WHEN** a pending Task wait uses a prepared reader and the Ledger still confirms its seat and the Worker observation is temporarily missing or confirms the same session on a new connection
- **THEN** the Server returns transient observation unavailability
- **AND** the client prepares a new reader for the same placement and resumes at its first unconfirmed position within the original wait timeout
- **AND** a confirmed seat or binding change remains an immediate refusal

#### Scenario: Resume a Task Report read or start of a wait during an observation gap

- **WHEN** the Ledger confirms the original placement and Report authority, but a pane has no observed session or the Worker connection changes between preparation and execution
- **THEN** the Server reports transient observation unavailability without returning any Report or reusing a spent proof
- **AND** the client prepares again for the same placement and targets within the original deadline
- **AND** a refreshed revision for the same session requires a fresh proof, including within the same Worker connection
- **AND** a gap in local observations during initial wait, Reader renewal or Report read recovery does not reset the original deadline or the verified placement
- **AND** a different observed session or denied authority remains a refusal, with guidance to inspect the Member seat
- **AND** Team directory preparation requires the same active coordinator ownership as the directory read before treating missing observation as retryable

#### Scenario: Renew a pending Task wait across reader lifetimes

- **WHEN** a prepared report reader reaches its announced lifetime while a Task wait is pending
- **THEN** the client prepares another reader within the original wait deadline
- **AND** it verifies the same Team, Member, placement, pane, and session before resuming at the first unconfirmed cursor
- **AND** it preserves a definitive refusal and does not repeat a confirmed Report

#### Scenario: Reprepare a shared Formation entry after restart

- **WHEN** the Server verifies the Worker, current placement and operation authority in the same Ledger view, sees no known binding mismatch, and identifies missing observation as the only barrier
- **THEN** the Server returns a typed transient refusal before execution and the client revalidates the original seat before resuming
- **AND** an authenticated issuer change for the client's own preparation permits the same recovery only with evidence of non-execution
- **AND** authority refusal, known binding mismatch and unknown proof remain immediate failures

#### Scenario: Reprepare a Member view during Worker replacement

- **WHEN** a prepared Member view has the same authorized Ledger placement but its Worker observation is temporarily unavailable or confirms the same session with a new revision
- **THEN** the Server rejects the old proof with typed observation unavailability and returns no view
- **AND** the CLI prepares a fresh proof for the original scope within its existing deadline
- **AND** changed placement, denied authority, a known binding mismatch, and an unknown proof remain immediate refusals
- **AND** before classifying an observation gap, the Server checks Team directory authority and verifies both Coordinator authority and target seating for a rebind preview
- **AND** a Member Message read or read-only send lookup checks its single-use proof and scoped read authority before returning that refusal
- **AND** a known binding or placement mismatch rejects a Message read or send lookup before checking the requested ID

#### Scenario: Refuse a write before admission while Worker observation recovers

- **WHEN** an authorized freshly prepared Task create, close, cancel, or Message write reaches its admission check during an observation gap
- **THEN** the Server refuses admission with typed observation unavailability before recording the command
- **AND** the CLI tells the caller it is safe to retry the original operation after the Worker observation returns
- **AND** an uncertain write result still requires reconciliation

#### Scenario: Reconcile a write whose reply is missing

- **WHEN** a write may have committed but its response was not observed
- **THEN** the client resolves the matching recorded result with the original Command ID, intent and authority
- **AND** an inconclusive lookup leaves the result unknown unless the original write can be settled by an exact repeat within the invocation deadline

#### Scenario: Recover a Message send using its recorded preparation

- **WHEN** Message preparation, lookup, or a submission proven unsent fails transiently
- **THEN** the client retries within the original deadline and verifies the same source seat
- **AND** after a possibly dispatched submission it looks up the original Command ID
- **AND** it returns an existing receipt or submits the original body once more only if the lookup confirms a still-open preparation
- **AND** an unavailable or unauthorized lookup leaves the outcome unknown

#### Scenario: Refresh evidence during Member Message preparation

- **WHEN** the second observation of the authorized binding during Member Message preparation lacks current evidence or confirms the same session with a different generation or revision
- **THEN** the Server rolls back the current Prepare transaction and returns observation unavailability without issuing a proof
- **AND** the client uses its existing preparation retry within the original deadline for the original binding
- **AND** a known different session, a pane known absent from the current snapshot, or a denial of authority remains a rejection

#### Scenario: Resume a write proven not to have executed

- **WHEN** a transient connection failure proves the request was unsent, or an authenticated typed refusal proves execution did not start
- **THEN** the client may wait and submit the same write with its original authority, input, and Command ID within the original deadline
- **AND** a generic error after possible execution cannot trigger that submission

#### Scenario: Preserve a Ledger reader refusal through the deadline

- **WHEN** the Ledger reader gate refuses a request before dispatch
- **THEN** the Server returns the typed reader-unavailable reason
- **AND** preparation, reads, and Worker retirement Check classify it through the shared retry policy
- **AND** reaching the deadline while awaiting recovery retains the reader reason
- **AND** an uncertain write remains uncertain if its recorded-command lookup cannot complete

#### Scenario: Close command admission before ending Worker streams

- **WHEN** a Server starts draining for intentional replacement
- **THEN** new commands and Worker connections receive the existing typed pre-dispatch refusal
- **AND** admitted unary requests retain their Worker observation until they finish or the existing drain budget expires
- **AND** existing Worker generation maintenance may complete within that same budget before the Server ends its streams
- **AND** a pending Task wait resumes its next unconfirmed page within its original timeout

#### Scenario: Show a notice while the Server response is pending

- **WHEN** a Server request, including any recovery, remains pending for one second
- **THEN** the interactive text CLI emits one localized stderr notice per invocation
- **AND** short requests, idle Result polling, JSON, pipes and noninteractive output emit no waiting notice
- **AND** the existing final diagnostic and original deadline still apply

### Requirement: Preserve acknowledged hooks across reconnection

The Worker SHALL durably accept a valid local hook within its existing
900 ms acknowledgement budget and reconcile the Receipt after network
recovery. New input SHALL remain gated on a current observation accepted
for the new Worker generation.

#### Scenario: Accept a hook during the handoff

- **WHEN** a valid pre-admitted hook reaches the Worker while the Server is unavailable
- **THEN** the local durable acknowledgement does not depend on Server availability
- **AND** after reconnection the Worker forwards the original Receipt without repeating input or duplicating the Ledger record
