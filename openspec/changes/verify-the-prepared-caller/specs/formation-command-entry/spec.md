## ADDED Requirements

### Requirement: Keep the verified caller fixed through Formation entry

Prepare and Execute SHALL bind caller authority to the same window, launch, conversation, and Worker generation. Delivery capability changes SHALL NOT invalidate the caller's identity.

#### Scenario: Only the caller's Message delivery capability changes

- **WHEN** an authorized Member prepares a seating change and the caller's delivery capability changes before execution
- **THEN** the capability change does not prevent execution under the same caller and placement

#### Scenario: A post-Prepare adapter check cannot read the conversation

- **WHEN** an initially verified caller is temporarily unreadable after Prepare
- **THEN** the existing operation may execute only if current Worker evidence still confirms the prepared window, launch, conversation, and generation

#### Scenario: The adapter observes a changed or ambiguous caller

- **WHEN** the live check observes a different identity, observes multiple candidates, or cannot establish the initial identity
- **THEN** the operation is refused with the existing diagnostic and does not change the Ledger
