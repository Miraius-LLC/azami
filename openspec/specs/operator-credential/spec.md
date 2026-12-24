# operator-credential Specification

## Purpose

Keep Server administration local and prevent a saved Operator credential
from granting authority to user and agent commands.

## Requirements

### Requirement: Retire saved Operator credentials from the CLI

The CLI SHALL refuse the former Operator credential commands and acting
flags at command entry. An enrolled Node and a verified seat SHALL supply
the authority for ordinary Formation commands. Server-local administration
SHALL keep its protected entry point.

#### Scenario: An old installation has saved Operator credentials

- **WHEN** an ordinary command runs with a saved Operator credential from an older installation
- **THEN** that credential grants no authority for the command
- **AND** the CLI never displays the saved credential value
