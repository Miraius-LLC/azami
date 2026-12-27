## ADDED Requirements

### Requirement: Choose the Worker display name in setup

Full `azami setup` SHALL offer a display name after interactive review and before applying setup. The prompt SHALL explain that authorized readers on the Server can see the name. Agent-scoped setup and the existing terminal consent requirements SHALL be preserved.

#### Scenario: Choose a name with a default

- **WHEN** full interactive setup reaches the name prompt
- **THEN** Enter or end of input retains a configured value, including an explicit empty value
- **AND** when the key is absent, the default is the OS machine name with a trailing `.local` removed, if the result is a valid nonempty display name
- **AND** the user may enter a different valid nonempty name

#### Scenario: Run setup with automatic consent

- **WHEN** full setup runs with `-y` or `--yes`
- **THEN** it saves the OS default only when the key is absent and the default is valid

#### Scenario: There is no current name or usable OS name

- **WHEN** the key is absent and setup cannot read a usable OS name
- **THEN** interactive setup offers entry without a default
- **AND** a blank answer, or setup with automatic consent, leaves the key absent

### Requirement: Save the chosen name for the selected Worker

Setup SHALL edit only `[worker].display_name` in the configuration selected for the Worker. It SHALL preserve other settings, comments, and file permissions and leave unreadable, malformed, or unchanged files untouched.

#### Scenario: Name a machine before Node enrollment

- **WHEN** an unregistered user accepts the OS default or enters a name
- **THEN** setup saves the choice in the implicit `worker.toml` before showing the existing `node add` guidance
- **AND** the Worker publishes the name when it first connects with the new enrollment

#### Scenario: Rename an existing machine

- **WHEN** full setup saves a different name for an existing Worker
- **THEN** the result shows the saved name and the existing restart step needed to publish it
- **AND** setup keeps the current Node and seats and does not restart the Worker to publish a name
