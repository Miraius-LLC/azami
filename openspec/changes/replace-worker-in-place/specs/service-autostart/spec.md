## ADDED Requirements

### Requirement: Preflight a managed Worker replacement without interrupting it

For an owned macOS or Linux Worker, a live replacement SHALL verify the
selected image, saved deployment inputs, enrolled Node and provider
observation before suspending the current Worker's delivery input.
Preflight SHALL leave the running generation and its Receipt intake
available.

#### Scenario: Candidate observation or enrollment check fails

- **WHEN** a pinned candidate cannot verify the saved provider endpoint or enrolled Node
- **THEN** the CLI reports the reason and the existing Worker continues with its current generation

#### Scenario: Candidate is ready to attempt replacement

- **WHEN** the preflight verifies the image, existing origin and Node, and obtains a valid initial snapshot
- **THEN** the update can begin even if that valid snapshot contains no open windows
- **AND** the snapshot confers no authority to apply input after replacement

### Requirement: Preserve Receipt evidence across cooperative Worker replacement

A cooperative managed Worker replacement SHALL keep the same Receipt
endpoint available, finish already accepted Receipt intake before
switching, and resume processing queued hooks within the existing hook
deadline. Saved Receipts SHALL retain their identities and SHALL be
reconciled without replaying provider input as part of the update.

#### Scenario: Hook arrives while the new image starts

- **WHEN** a valid hook connects during the bounded handoff on macOS or Linux
- **THEN** the same service process receives and durably acknowledges the Receipt within its original deadline
- **AND** the Server records that evidence exactly once when it is able to accept it

#### Scenario: The old Worker cannot finish in-flight work

- **WHEN** accepted Receipt intake cannot finish within the bounded drain or an admitted input attempt cannot be reconciled across generations
- **THEN** replacement does not proceed and the CLI reports that it is deferred or unconfirmed
- **AND** the old Worker retains the intake endpoint and resumes delivery when its existing admission fence permits

#### Scenario: Codex may have taken the input

- **WHEN** a Codex submission loses its reply while the Worker is replacing
- **THEN** the next generation reconciles the same Delivery ID, original conversation and original reference only when that direct delivery can be reconciled across generations
- **AND** the update itself neither marks the input unsent nor resubmits its body

#### Scenario: Saved evidence and a temporary Codex outage

- **WHEN** saved Receipt evidence exists for a Delivery and its native reply was lost
- **THEN** settlement of the saved evidence precedes opening input for that Delivery ID
- **AND** a temporarily unavailable Codex endpoint resumes its reconciliation automatically on the same or a later Worker connection

#### Scenario: The original conversation cannot be reconciled

- **WHEN** the original conversation and reference cannot be reconciled across generations
- **THEN** the existing Worker keeps that Delivery pending and the update defers
- **AND** the Delivery is not submitted as a first attempt to another conversation

#### Scenario: A planned stop drains an active Delivery

- **WHEN** the Worker starts shutting down while an admitted Delivery is still finishing
- **THEN** the Worker continues accepting and saving valid hook Receipts until the Delivery drains
- **AND** after the Delivery drains, it finishes any already accepted Receipt within its original deadline before closing intake
- **AND** ordinary and late Receipts have separate 64-entry pending limits, applied after validation without blocking intake for the other kind

### Requirement: Report the outcome of a managed Worker replacement

The service SHALL distinguish a confirmed candidate, a restored previous
image, an unconfirmed replacement, and a stopped service. It SHALL keep
the verified return image until the candidate reaches readiness. A
cooperative failure SHALL return to the previous image at most once.

#### Scenario: Candidate detects an early startup failure

- **WHEN** the replacement detects a terminal startup failure while it still owns the Receipt endpoint
- **THEN** it attempts one return to the verified previous image without closing that endpoint
- **AND** the CLI reports the restored image only after readiness is verified

#### Scenario: Candidate crashes before it can recover

- **WHEN** the candidate exits before recovering itself
- **THEN** status reports that the service stopped, retains the activation phase and verified return image, and shows the existing restart and log guidance
- **AND** the CLI does not report that Receipts were accepted in the crash gap

#### Scenario: Same PID with readiness still pending

- **WHEN** the new image has the same service PID but the local intake or new-generation observation is unconfirmed
- **THEN** status reports the activation as pending or unknown
- **AND** a repeat request inspects the pending activation without starting a second Worker

#### Scenario: Receipt acceptance restarts after its deadline

- **WHEN** an in-place replacement resumes Receipt acceptance after the 900 ms hook deadline
- **THEN** the update is reported as degraded and is not counted as a successful live update

#### Scenario: The retirement Seal reply is lost

- **WHEN** the Worker cannot determine whether its Seal was committed
- **THEN** the previous image resumes only under a fresh generation
- **AND** the previous connection generation is not reopened

### Requirement: Convert an owned legacy Worker registration during a planned restart

Installing over a running legacy parent-child service SHALL leave that
service active. With a known build difference, install SHALL report the
planned restart procedure. At that restart, the same owned registration
and enrollment SHALL start one
Worker process. The conversion SHALL use no compatibility child.
Windows SHALL retain its foreground Worker behavior.

#### Scenario: Install finds an active legacy host

- **WHEN** a new build is selected while a legacy host is running
- **THEN** install describes the restart that lets active input and accepted Receipts settle during shutdown
- **AND** install does not stop the old host or launch a replacement

#### Scenario: Install finds the selected build already running

- **WHEN** the single-process Worker is running the selected build and the saved PATH is unchanged
- **THEN** install leaves it running without restart guidance

#### Scenario: Both Server and Worker are replaced

- **WHEN** the deployment replaces both components
- **THEN** the Server is replaced first
- **AND** the previous Worker reconnects to it and verifies its handoff state before the Worker is replaced


### Requirement: Retry Receipt connection during an owned Worker restart

A Receipt hook SHALL retry pre-write connection failures when an active
managed restart marks the socket as temporarily unavailable. It SHALL
use the original hook deadline and keep the successful connection path
immediate. Accepted Receipts remain subject to durable acknowledgement.

#### Scenario: The previous listener has removed its socket

- **WHEN** a Receipt hook finds the private endpoint's restart marker locked by the managed restart and the socket is absent
- **THEN** the hook retries the connection within its original deadline
- **AND** on a successful connection, it submits the Receipt once and waits for durable acknowledgement

#### Scenario: A stopped Worker has no active restart

- **WHEN** the socket is absent or refuses the connection and the managed restart marker is unlocked or missing
- **THEN** the Receipt hook returns without retrying

#### Scenario: The hook has already written its Receipt

- **WHEN** the hook loses the acknowledgement after writing to a connected Worker
- **THEN** it uses the existing unconfirmed-Receipt diagnostic
