## ADDED Requirements

### Requirement: Authorize Antigravity Member operations for the current conversation

Azami SHALL enable Antigravity CLI Task reads and Report writes only for a live provider binding that identifies the current conversation in the authorized local pane. The initial scope SHALL cover the macOS standalone TUI. Manual Message reads and writes for Antigravity are outside this phase. A previously seen ID SHALL NOT authorize an operation when current evidence is missing, ambiguous, or disconnected. The manual role guide SHALL remain available without a verified seat.

#### Scenario: Complete a Task from the verified Antigravity conversation

- **GIVEN** the coordinator has seated an Antigravity conversation with verified live evidence
- **WHEN** the Member lists their Tasks or submits a Result from that conversation
- **THEN** Azami uses its existing seated Member preparation and authorization for the intended Team and Member
- **AND** the coordinator can read the recorded Result through the normal Report workflow

#### Scenario: Switch conversations without changing the pane or process

- **GIVEN** conversation A holds a Member seat and the Antigravity TUI changes to conversation B through `/resume` in the same pane and process
- **WHEN** execution tries to read A's Tasks or write A's Result before any prompt is submitted in B, including execution that resumes after preparing in A
- **THEN** Azami returns no Task content for A, sends no Result RPC and records no Result for A
- **AND** stale observation, a delayed event for A, or earlier Member preparation does not authorize the command with either implicit or explicit seat selection

#### Scenario: Lose the attachment that established the binding

- **WHEN** Antigravity detaches, its pane closes, or the observation connection loses continuity
- **THEN** Azami requires fresh evidence for the authorized pane before granting Member access
- **AND** the existence of the same conversation in history or another pane does not authorize the original seat
