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
- **THEN** the next generation reconciles the existing Delivery and window identity through the direct delivery contract
- **AND** the update itself neither marks the input unsent nor resubmits its body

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

### Requirement: Convert an owned legacy Worker registration at ordinary start

An owned macOS or Linux Worker using the legacy parent-child layout SHALL
remain available during a compatible install. The next ordinary service
start SHALL select the single-process Worker using the existing
registration and enrollment. Windows SHALL retain its foreground Worker
behavior.

#### Scenario: The legacy host is still running after install

- **WHEN** a compatible bridge build is installed into a running legacy host
- **THEN** Receipt intake stays available via the legacy host and status shows that single-process conversion is pending ordinary service start
- **AND** installation does not stop or restart the service to force conversion

#### Scenario: The service next starts from its owned registration

- **WHEN** the registered compatible image starts normally after the old host has stopped
- **THEN** it starts one Worker process with the same configuration, Node, provider endpoint and Receipt spool
- **AND** no extra installation command, enrollment or seating action is required
