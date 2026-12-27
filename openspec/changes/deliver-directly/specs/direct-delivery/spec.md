## ADDED Requirements

### Requirement: Recover a recorded delivery through its original intent

The Server SHALL use one conditional claim for recorded delivery. Every
provider write SHALL use the authorized destination and committed input
permission. Queue acceptance or possible input SHALL prevent another
submission. A late matching Receipt SHALL settle its original attempt.

#### Scenario: A Message or closure notice cannot identify the agent before input

- **WHEN** the Worker cannot verify the recipient agent before input
- **THEN** the Worker reports definitive non-submission for the original offer
- **AND** the Server waits at least 250 ms before the first retry and revalidates the current seat or frozen closure destination before reoffering the original item
- **AND** after another such refusal, each existing Worker heartbeat can reoffer a matching Message until its delivery deadline
- **AND** the sender can see why the Message is waiting and is advised to leave the original delivery in place

#### Scenario: A Team closure notice is waiting for the original conversation

- **WHEN** the notice is held before input and the original conversation becomes available within five minutes of the notice being recorded
- **THEN** the Server can reoffer the original notice only to the frozen Node, window, conversation, and placement
- **AND** an expired notice does not trigger another offer
- **AND** ordinary Messages to the retired seat remain ineligible for input

#### Scenario: A previous attempt may already have entered

- **WHEN** the provider accepted the item into its queue, or the original attempt might have written input
- **THEN** recovery never submits the body again
- **AND** existing status reports keep queue acceptance distinct from a started Receipt or unknown result

#### Scenario: Codex accepts input into its active turn

- **WHEN** Codex acknowledges the delivery with the same turn ID and that turn is still in progress
- **THEN** the sender sees that the delivery is waiting for the recipient's turn and receives no non-delivery notice
- **AND** the original Message expiration and loss of the window or Worker still apply
- **WHEN** the turn ends
- **THEN** the original Receipt or exact conversation input confirms the delivery, otherwise the sender sees an unknown result and one notice
- **AND** Azami never submits the original body again

### Requirement: Choose the input route before permission

The Worker SHALL use a native route when the provider supports one. A failed
or unavailable native route SHALL NOT authorize terminal submission. Only the
host plugin may submit through the official host API, under the established
first-input authorization for a window without a conversation or the expected
conversation fence for a recipient without any native route.

#### Scenario: An established conversation has no supported native route

- **WHEN** the official host API can verify the expected conversation and submit the whole item as one operation
- **THEN** the plugin may submit once under the recorded input permission
- **AND** if the host cannot enforce the target or no eligible route can hand off, the Worker records the deferral without submitting input and applies the existing sender notification policy

#### Scenario: The expected conversation or input deadline is no longer current

- **WHEN** the expected conversation changes or the deadline expires before any submission
- **THEN** the official host operation sends neither text nor a submit action and reports definitive non-submission

#### Scenario: The response was lost after possible host input

- **WHEN** the host operation may have written input and its response was lost
- **THEN** the Worker records an uncertain outcome against the original attempt and does not repeat the submission

#### Scenario: The host confirms submission within the deadline

- **WHEN** the official host operation confirms submission to the expected conversation within the deadline
- **THEN** the Worker records the available handoff evidence separately from evidence of turn start

#### Scenario: The first item starts a conversation

- **WHEN** a verified window without a conversation is authorized for its first input
- **THEN** the plugin may send the whole item once through the official host API

#### Scenario: Native input fails

- **WHEN** a supported native route refuses input, is unavailable, or may already have written it
- **THEN** the Worker does not fall back to host input
- **AND** it uses the original attempt's evidence to report deferral or reconcile possible input
