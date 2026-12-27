## ADDED Requirements

### Requirement: Show local delivery settings in Picker
The Settings tab SHALL show the local Node display name, Worker state, Worker login and failure recovery policies, Worker build, and bundled agent Hook and skill status. Azami SHALL provide the read-only facts through the executable binding. Picker SHALL leave the first window list independent of these reads.

#### Scenario: Inspect the local Worker
- **WHEN** someone opens Settings
- **THEN** Picker shows Worker readiness and login start even in a narrow panel
- **AND** it distinguishes the running and selected builds if a restart would switch them
- **AND** it recommends `azami worker restart` when the Worker does not restart automatically after a crash
- **AND** it marks an unset Node name separately from unreadable information

#### Scenario: Inspect agent integrations
- **WHEN** Settings receives the Hook and skill checks
- **THEN** Picker shows their status for each declared agent and repair guidance where necessary
- **AND** it summarizes non-default delivery overrides without displaying file paths
