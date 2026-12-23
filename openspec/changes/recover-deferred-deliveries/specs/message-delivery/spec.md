# Message delivery delta

## MODIFIED Requirements

### Requirement: Reconcile without repeating agent input

For a `RECONCILE` offer, the Worker SHALL look up matching evidence
without submitting input. It SHALL preserve command identity when
retrying a Receipt. On a repeated `HAND_OFF` for the same Delivery,
the Worker SHALL submit only if available evidence confirms no prior
submission occurred. A missing Receipt SHALL NOT count as that
evidence. Automatic recovery of a deferred outcome SHALL use a distinct
successor Delivery under the recovery requirements below; it SHALL NOT
reopen the old Delivery or weaken these rules for repeated offers.

#### Scenario: Reconnect after a lost Receipt response

- **WHEN** the Worker reconnects with evidence for the earlier handoff and its original Receipt command ID
- **THEN** it may retry the receipt RPC with that same command ID and Delivery identity
- **AND** the agent receives no new input during reconciliation

#### Scenario: Retry an offer after an uncertain handoff

- **WHEN** a reconnect or retry returns `HAND_OFF` for a Delivery that may already have submitted input
- **THEN** the Worker performs read-only evidence lookup without attempting another input route
- **AND** missing evidence leaves the outcome unconfirmed

#### Scenario: Reoffer a Delivery that never submitted input

- **WHEN** a repeated `HAND_OFF` arrives with positive evidence of non-submission and an eligible verified destination
- **THEN** the Worker may submit input under the route selection rules

#### Scenario: Recover an offer after replacing the server

- **WHEN** a Worker subscribes in a new generation and reports a verified destination for a fenced Delivery reserved only in an earlier generation
- **AND** the Assignment is still open at the same binding and the Ledger records no input admission, Receipt, or deferral for the Delivery
- **THEN** the server reserves the same Delivery ID for the new generation in a serialized Ledger write and offers it after commit, without requiring an Assignment retry
- **AND** the earlier generation cannot obtain input admission for the replaced offer
- **AND** an offer without a recorded outcome can delay subsequent offers only for a bounded interval

#### Scenario: Reconnect without evidence

- **WHEN** the Worker cannot establish what happened to the original handoff
- **THEN** reconciliation leaves the outcome unconfirmed and submits no input

#### Scenario: Isolate unreadable Team history during discovery

- **WHEN** discovering an offer encounters an unsupported Event version, invalid Event, or unreplayable history for a Team
- **THEN** the server skips that Team's candidate and continues discovering other Teams' offers on the same Worker subscription
- **AND** the server warns once per skipped Team in that subscription with its ID and an error classification, without logging content
- **AND** database access failures and commands targeting the unreadable Team retain their existing error handling

## ADDED Requirements

### Requirement: Recover transient proven non-submission automatically

Azami SHALL automatically retry recoverable non-submission for an open Task using the original Message and unchanged destination. Recovery SHALL require durable evidence of non-submission and preserve the original Task identity, scope, acceptance criteria and reports. It SHALL require no new command or coordinator retry decision.

#### Scenario: Drain a burst after Worker capacity returns

- **WHEN** the bounded offer queue is full and Deliveries are deferred before admission for Worker capacity
- **THEN** those Tasks remain visible as waiting for recovery
- **AND** recovery continues on the same Worker connection after capacity returns, eventually handing off each once while it remains eligible
- **AND** neither cancellation nor Task recreation is required

#### Scenario: Resume a Task as the subscription drains

- **WHEN** a Task could not reserve a slot on a full Server subscription or the Worker reported capacity before input
- **THEN** draining the Server subscription or recording Worker progress, respectively, SHALL make the next eligible queued Task available to the existing Worker readiness check without waiting for its first scheduled retry
- **AND** the readiness check and fenced input rules SHALL still apply, with the existing backoff after an unsuccessful check

#### Scenario: Another Task arrives for the same window while an earlier Task is at capacity

- **WHEN** a new Task is recorded for a window with an earlier capacity-waiting Task
- **THEN** the new Task SHALL remain in Ledger order behind that Task even when a subscription slot opens
- **AND** normal offers SHALL give the recovery stream an opportunity to run
- **AND** an older capacity wait SHALL retain its place when the Worker reports progress and the Server subscription also held overflow

#### Scenario: A capacity recovery reservation survives a Worker reconnect

- **WHEN** the first capacity-waiting Task has a committed fenced successor and the Worker disconnects before input admission
- **THEN** the successor SHALL retain the original Task's place in its window's queue
- **AND** the new subscription SHALL reoffer that successor before advancing later capacity-waiting Tasks for the same window

#### Scenario: Reconnect with Tasks already reserved for the same window

- **WHEN** a Worker reconnects with multiple fenced Task reservations that can be replaced for the same window
- **THEN** the Server SHALL select them by the original Ledger registration sequence across Teams
- **AND** a later candidate blocked by an earlier eligible Task SHALL remain pending for reevaluation on the same subscription
- **AND** a current observation that positively replaces an earlier destination SHALL allow the next eligible Task to proceed, while a missing observation SHALL preserve the earlier place
- **AND** a matching Task creation retry SHALL retain its place from fence commit until the Worker subscription yields its offer
- **AND** if the retry ends after committing the fence or with an uncertain commit, before handing off the offer, the Server SHALL retire that Worker generation before releasing the pending offer so the next generation can resume in order

#### Scenario: Capacity recovery has no scheduled time yet

- **WHEN** a Task is waiting for automatic capacity recovery and no next check time is available
- **THEN** human-readable status SHALL say the original Delivery is queued for automatic recovery
- **AND** it SHALL preserve the reason and leave the structured next check timestamp absent

#### Scenario: Recover a disconnected Worker or missing Codex executable

- **WHEN** a Delivery has proven non-submission because the Worker was unavailable or a supported native endpoint was temporarily unavailable
- **THEN** Azami retains the recovery intent across server and Worker restarts
- **AND** after connection, observation and native-route checks succeed it attempts the original Message through the eligible native route
- **AND** temporary observation failures are treated the same way

### Requirement: Distinguish blocked delivery from recoverable causes

Azami SHALL classify recovery from typed cause and input evidence together. Payload size, changed conversation, invalid Delivery identity and unsupported runtime SHALL stop automatic recovery. A broad no-route reason without sufficient classification SHALL remain blocked until read-only diagnosis establishes a supported recoverable cause. Unknown reason values SHALL fail closed.

#### Scenario: Keep a replacement conversation safe

- **WHEN** the pane now contains another session or the Task generation has changed
- **THEN** no successor for the old handoff is admitted into that conversation
- **AND** status and inbox explain that the destination changed

#### Scenario: Keep oversized and invalid inputs blocked

- **WHEN** the complete rendered payload is too large or the original Delivery frame identifier is invalid
- **THEN** automatic recovery does not repeatedly submit that input
- **AND** the assignee can still read the existing Task through inbox where its Task remains accessible

#### Scenario: Distinguish missing executable from unsupported runtime

- **WHEN** no native route is eligible
- **THEN** diagnosis distinguishes a supported runtime with a temporarily unavailable endpoint from an unsupported runtime or changed session
- **AND** only the recoverable classification with non-submission evidence can lead to a successor

### Requirement: Preserve the admission proof boundary during recovery

Before admission, a durable deferral recorded while no admission or Receipt exists SHALL establish non-submission. After admission, recovery SHALL require a definitive non-submission report validated against that exact admission, Delivery, Worker and generation. No missing Receipt, timeout, disconnect, expired lease or abandonment SHALL substitute for this proof.

#### Scenario: Retry definitive non-submission after admission

- **WHEN** the selected adapter proves no input was sent and the server validates its report against the exact admission
- **THEN** a recoverable cause can authorize a successor with a fresh admission and correlation binding
- **AND** the previous admission and non-submission evidence remain in history

#### Scenario: Preserve ambiguous input

- **WHEN** input may have been sent but its response is lost, or its lease expires or is abandoned
- **THEN** Azami does not authorize another input for that handoff intent
- **AND** it retains read-only reconciliation and existing uncertainty guidance
- **AND** it does not switch to Herdr typing or another native route to escape the uncertainty

### Requirement: Serialize all attempts of one handoff intent

Azami SHALL preserve an immutable link from every successor to its predecessor and original Message intent. At most one successor per predecessor and one active attempt per intent SHALL exist. Creation and admission SHALL reject stale attempts and recheck every earlier attempt for accepted or unresolved input. Repeated scheduling and command retries SHALL not create another handoff intent.

#### Scenario: Race two recovery schedulers

- **WHEN** reconnect recovery and a timer concurrently retry the same deferred attempt
- **THEN** they obtain the same committed successor or one observes that it already exists
- **AND** only that successor can receive a new input admission

#### Scenario: Restart after committing a successor

- **WHEN** the server stops after reserving a successor but before sending it
- **THEN** recovery resumes that successor using existing offer fencing
- **AND** it does not register another successor of the same predecessor

#### Scenario: Stop automatic wake after manual continuation

- **WHEN** the assignee reports on the original Task before successor admission, or the Task is closed, cancelled, handed over or its Run ends
- **THEN** the admission and scheduling checks stop automatic recovery of that original handoff
- **AND** a race after admission does not claim that already admitted input was recalled

#### Scenario: Reject competing deliveries and late evidence

- **WHEN** another registration attempts to bypass the active attempt for the same original Message intent
- **THEN** the system rejects it or returns the existing attempt without authorizing duplicate input
- **AND** late evidence remains associated with its original Delivery and never supplies admission authority for its successor

### Requirement: Bound recovery work without requiring reconnection

Azami SHALL retry recoverable failures with bounded per-Node scheduling, backoff and fair ordering while the Task remains eligible. Recovery SHALL operate on an unchanged live connection and resume from durable state after restart. Loss of a wake notification SHALL not strand a recoverable Task. Connection or binding readiness SHALL be checked before any input.

#### Scenario: Repeat an unchanged readiness check

- **WHEN** repeated checks produce the same classified recovery outcome
- **THEN** they do not append Ledger Events for counters or retry timestamps
- **AND** after restart Azami rebuilds conservative backoff without inferring non-submission from time
- **AND** definitive proof and successor links remain durable

#### Scenario: Avoid a retry storm

- **WHEN** native input remains unavailable across repeated recovery checks
- **THEN** retry frequency is bounded and other eligible Tasks continue to receive turns
- **AND** the current reason and next retry time remain inspectable

### Requirement: Expose recovery in existing status and inbox

Status and inbox SHALL distinguish waiting, retrying, recovered, blocked and uncertain handoffs in English, Japanese and structured JSON. They SHALL expose Task, original and current Delivery identity, attempt count, current cause, proof category, and next retry time when scheduled. Historical deferrals SHALL remain readable without appearing as current unresolved failures after recovery.

#### Scenario: Observe the two capacity deferrals

- **WHEN** the coordinator reads status or inbox before and after the two waiting Tasks recover
- **THEN** current waiting counts decrease after recovery and the original deferral history remains available
- **AND** queue acceptance alone is not presented as an agent turn-start Receipt

#### Scenario: Explain a blocked or uncertain handoff

- **WHEN** a Delivery cannot safely recover automatically
- **THEN** status and inbox show the specific blocking reason and existing inspection or inbox-continuation guidance
- **AND** they do not instruct agents to blindly resend or invent a retry command

#### Scenario: Explain why a handoff is waiting

- **WHEN** a handoff is deferred because the queue is full, its Worker is offline, paused or incompatible, or native selection finds a missing executable, unsupported agent or missing socket
- **THEN** Task list or Team status exposes the applicable reason and a safe next step
- **AND** clients and readers that predate the detail continue to use the base deferral reason
- **AND** recovery summaries retain their existing reason codes and carry additional waiting detail in a separate optional field

### Requirement: Gate recovery across supported upgrades

Recovery events and protocol fields SHALL be versioned and capability gated. Existing histories SHALL remain readable, and recovery SHALL remain disabled where required reader or Worker support is absent. Historical Deliveries SHALL become eligible only when their stored evidence establishes the same proof and identity invariants as new Deliveries.

#### Scenario: Read an old deferred Delivery

- **WHEN** a historical deferral has sufficient evidence, an unambiguous original intent and unchanged eligible destination
- **THEN** a compatible server can recover it through the same serialized successor path
- **AND** an ambiguous or insufficiently classified history remains visibly blocked rather than guessed safe

#### Scenario: Mix old and new components

- **WHEN** required ledger readers or the target Worker do not support recovery
- **THEN** no unsupported recovery event or input attempt is emitted
- **AND** existing reads and safe manual inbox continuation remain available
