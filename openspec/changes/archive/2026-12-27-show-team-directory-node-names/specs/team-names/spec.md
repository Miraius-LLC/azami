## ADDED Requirements

### Requirement: Report coordinator Node names in the Team directory

Authorized Team directory pages SHALL include the registered display name of each coordinator's Node when available. The JSON output of `team list` SHALL expose that name in `coordinator_node_name`. Terminal output SHALL retain its existing columns and values.

#### Scenario: List Teams on multiple Nodes

- **WHEN** an authorized directory page includes Teams coordinated on different Nodes
- **THEN** each row includes the display name registered for its coordinator's Node
- **AND** a row whose coordinator has no registered Node display name has no name in the response
