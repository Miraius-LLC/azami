# Spec Delta

## ADDED Requirements

### Requirement: Reconcile a Claude window with a registered custom socket

When the default Claude Code socket is absent, the Worker SHALL use a socket
named in the foreground process registration as evidence only after verifying
its local owner and peer and rechecking the foreground process generation and
conversation. Picker SHALL show one row when that evidence matches the ordinary
terminal observation of the same window. It SHALL keep its established address
when one has already been selected.

#### Scenario: One Claude Code window appears through both sources

- **GIVEN** a Claude Code process in a Herdr pane listens on the socket named in its current registration outside the default socket directory
- **WHEN** the Worker verifies the same live foreground process and conversation through the Herdr pane and ordinary terminal
- **THEN** Picker shows one candidate for that window at its established address if present

#### Scenario: The registered socket cannot prove the foreground session

- **WHEN** the socket is absent, its peer does not match, or the foreground process or conversation changes during verification
- **THEN** the Worker does not use that socket as evidence to merge rows or authorize that session
- **AND** any independently verified candidate remains available under the existing selection rules
