## MODIFIED Requirements

### Requirement: Choose the Worker display name in setup

Full `azami setup` SHALL offer a display name after interactive review and before applying setup. The prompt SHALL explain that authorized readers on the Server can see the name. Agent-scoped setup and the existing terminal consent requirements SHALL be preserved.

#### Scenario: Choose a name with a default

- **WHEN** full interactive setup reaches the name prompt
- **THEN** Enter retains a configured value, including an explicit empty value
- **AND** when the key is absent, the default is the OS machine name with a trailing `.local` removed, if the result is a valid nonempty display name
- **AND** the user may enter a different valid nonempty name

#### Scenario: Run setup with automatic consent

- **WHEN** full setup runs with `-y` or `--yes`
- **THEN** it saves the OS default only when the key is absent and the default is valid

#### Scenario: There is no current name or usable OS name

- **WHEN** the key is absent and setup cannot read a usable OS name
- **THEN** interactive setup offers entry without a default
- **AND** a blank answer, or setup with automatic consent, leaves the key absent

#### Scenario: The name prompt receives end of input

- **WHEN** the name prompt receives end of input before any bytes are read
- **THEN** setup reports that input was closed and stops before saving a name or applying the plan
