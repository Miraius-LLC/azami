# Spec Delta

## MODIFIED Requirements

### Requirement: Count only unmarked prompts as use

A prompt-driven move SHALL require an unmarked UserPromptSubmit from a
verified session in the seated lineage on the same enrolled Node and OS
user. A prompt with an Azami marker SHALL NOT count as use, including an
invalid frame, unmatched correlation or failed correlation lookup.
Genuine reports SHALL use the existing Delivery evidence checks.

#### Scenario: A verified foreground branch receives peer input

- **WHEN** the verified B receives an unmarked prompt from an app, interactive client or another Claude session
- **THEN** the prompt counts as use
- **AND** the hook forwards only evidence and does not store the prompt body

#### Scenario: A move notification, Task, Message or forged frame is received

- **WHEN** UserPromptSubmit contains an Azami marker
- **THEN** it does not move the seat even before its Receipt commits or when the correlation cannot be verified
- **AND** any genuine Receipt is recorded on its original Delivery

### Requirement: Exclude recognized automatic notifications

For prompt-driven moves, the hook SHALL classify the input locally and
forward only classification and hook identity without the prompt body.
Known completion envelopes, whitespace, other input starting with `<`,
unsupported Claude versions and changed prompt hook formats SHALL NOT
authorize prompt-driven moves. Qualifying unmarked plaintext on an
eligible branch MAY move seats without an independent assertion of
who sent it.

#### Scenario: A retained background command completes after a foreground switch

- **WHEN** Claude emits its own completion notification on B
- **THEN** the hook classifies it as an automatic notification
- **AND** it does not move seats or advance use order

#### Scenario: Notification evidence cannot be classified

- **WHEN** the version or hook format is unsupported for prompt classification
- **THEN** that prompt does not move the seat

#### Scenario: An indistinguishable plain automatic input is counted

- **WHEN** an automatic submission has the same qualifying plain input shape as user or peer input
- **THEN** the observed branch may move the seat
- **AND** until the seat moves again, the replacement placement may receive Deliveries and exercise Member authority
- **AND** a later move does not undo those effects

### Requirement: Verify foreground attachment

The provider check SHALL independently establish current foreground
attachment before a prompt or clear can move a seat.

#### Scenario: A detached Claude runtime receives an unmarked prompt

- **WHEN** a Claude background, attach or bg-spare runtime has no independently verified foreground attachment
- **THEN** seats, Member authority and new Delivery destinations stay unchanged
- **AND** the existing recovery path is shown

### Requirement: Bind persisted branches to their launch and transcript

The Ledger SHALL bind a continuation branch to its process launch and
verified transcript file when available. A verified clear MAY record a
same-launch branch before its transcript exists. Such a branch SHALL
NOT supply transcript ancestry for a prompt-driven move. A later
verified prompt on that exact branch and launch MAY establish its file
pin in the writer. An existing file pin SHALL match before use.

#### Scenario: A restarted process reuses a stored pane and session

- **WHEN** the current Worker observes the same pane and session in a different process launch after losing its local history
- **THEN** the claim does not reattach to the stored branch or move seats

#### Scenario: The transcript has been replaced

- **WHEN** a claim names a stored branch with a different transcript file identity
- **THEN** the claim does not reattach to the stored branch or move seats

#### Scenario: Clear precedes both transcripts

- **WHEN** a previously verified foreground launch clears and either conversation has yet to create its transcript
- **THEN** the verified same-launch clear can move its eligible seats
- **AND** a branch without a file pin cannot authorize a prompt-driven fork or resume

## ADDED Requirements

### Requirement: Move seats on a verified foreground Claude clear

A verified Claude clear SHALL move eligible seats before a destination
prompt. The Worker SHALL pair authenticated clear-end and clear-start
hooks for distinct Sessions in the same live foreground launch and
terminal window, including plain terminals. The Server SHALL compare the
source placement and current destination observation and preserve the
verified window address in the continuation commit.

#### Scenario: Clear completes before the next prompt

- **WHEN** a supported foreground Claude launch clears from A to B and both Sessions and their lineage are verified
- **THEN** the existing Member and Role move to B before any prompt is required
- **AND** a Message sent after the placement commits reaches B once

#### Scenario: The clear evidence is incomplete or stale

- **WHEN** either hook is missing, caller evidence disagrees, the window or launch changes, or the verification deadline expires
- **THEN** the automatic claim leaves the placement and its Deliveries unchanged

#### Scenario: A later start cannot consume an interrupted clear

- **WHEN** another same-launch lifecycle hook intervenes and its verification is pending, or the Worker observes an intervening Session
- **THEN** the earlier End cannot be consumed while the pair is unresolved
- **AND** a confirmed interruption prevents a later Start from moving the seat or its Deliveries with that End

#### Scenario: The same pane has a different window

- **WHEN** the historical A window, the committed placement window and the current B window are not all known and equal
- **THEN** the clear claim leaves that placement and its Deliveries unchanged

#### Scenario: A clear is superseded or replayed

- **WHEN** a newer transition replaces the destination, the current lineage head differs from the exact clear source, or the same completed pair is seen again
- **THEN** the stale or repeated claim cannot modify any placement

#### Scenario: Delivery overlaps the transition

- **WHEN** an offer for A arrives during or after the clear and B is already the live session
- **THEN** the offer is withheld or rejected without starting input in A or B
- **AND** an admitted, unresolved or started attempt and its late Receipts stay with the original Delivery

### Requirement: Qualify provider behavior separately for a clear

A clear SHALL be enabled only for a Claude Code version and platform
whose lifecycle evidence, before-prompt identity and stale-input
behavior are verified for the observation path in use. Clear qualification
SHALL NOT grant unmarked prompt classification eligibility. Missing
support on either protocol peer SHALL preserve explicit recovery and
existing prompt behavior.

#### Scenario: The provider version or peer lacks clear support

- **WHEN** the version is unsupported or unknown, or the Server and Worker do not both support clear evidence
- **THEN** a clear does not automatically move the seat
- **AND** the existing explicit recovery remains available

#### Scenario: An intermediate Session is missing from the Worker evidence

- **WHEN** a version, OS and observation path cannot distinguish a direct clear from a transition through an unobserved intervening Session
- **THEN** automatic clear stays disabled for that combination

#### Scenario: A version qualifies for clear only

- **WHEN** the version qualifies for clear but lacks prompt classification support
- **THEN** a verified clear can move the seat and a prompt does not authorize a move
