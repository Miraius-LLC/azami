## ADDED Requirements

### Requirement: Recover a recorded delivery through its original intent

The Server SHALL use one conditional claim for recorded delivery. Every
provider write SHALL use the authorized destination and committed input
permission. Queue acceptance or possible input SHALL prevent another
submission. A late matching Receipt SHALL settle its original attempt.

#### Scenario: A transient refusal proves that an ordinary Message did not enter

- **WHEN** the Worker proves that an ordinary Message was not submitted
- **THEN** the Server uses each existing heartbeat until the delivery deadline to claim the Message for the current authorized recipient
- **AND** removal, expiry, or newer input evidence prevents a write

#### Scenario: A Team closure notice is still waiting after five minutes

- **WHEN** five minutes have passed since the first verified refusal
- **THEN** heartbeat alone no longer reoffers the closure notice
- **AND** an eligible connection or observation change within the existing delivery lifetime rechecks the frozen recipient before a claim

#### Scenario: A previous attempt may already have entered

- **WHEN** the provider accepted the item into its queue, or the original attempt might have written input
- **THEN** recovery never submits the body again
- **AND** existing status reports keep queue acceptance distinct from a started Receipt or unknown result

### Requirement: Choose the input route before permission

The Worker SHALL use a native route when the provider supports one. A failed
or unavailable native route SHALL NOT authorize terminal submission. Only the
host plugin may submit through the official host API, under the established
first-input authorization for a window without a conversation or the expected
conversation fence for a recipient without any native route.

#### Scenario: An established conversation has no supported native route

- **WHEN** the official host API can verify the expected conversation and submit the whole item as one operation
- **THEN** the plugin may submit once under the recorded input permission
- **AND** the absence of that host guarantee leaves the item waiting without input

#### Scenario: The first item starts a conversation

- **WHEN** a verified window without a conversation is authorized for its first input
- **THEN** the plugin may send the whole item once through the official host API

#### Scenario: Native input fails

- **WHEN** a supported native route refuses input, is unavailable, or may already have written it
- **THEN** the Worker does not fall back to host input
- **AND** it uses the original attempt's evidence to report deferral or reconcile possible input
