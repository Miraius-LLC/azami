## ADDED Requirements

### Requirement: Preserve the Worker adapter when registration cannot be read

An explicit Worker restart SHALL preserve the saved adapter and report that its registration could not be verified if the enabled adapter's local registration is unreadable or incomplete. Confirmed absence or disablement SHALL continue to remove the adapter from the restart plan.

#### Scenario: A previously readable registry becomes unreadable

- **GIVEN** the Worker has a saved terminal adapter and local approval
- **WHEN** the user requests a restart and the adapter's registry cannot be read
- **THEN** the command reports the unverified registration before changing the saved adapter
