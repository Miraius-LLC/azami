## ADDED Requirements

### Requirement: Preserve native window evidence during a conversation probe failure

A temporary failure to verify the conversation SHALL leave the previously verified native window visible as unverified while its terminal and process instance still match. Input SHALL require fresh conversation verification.

#### Scenario: A native listener stops answering temporarily

- **GIVEN** a native window was verified and its terminal and process instance remain live
- **WHEN** its conversation probe does not return in time
- **THEN** the Worker retains the window without advertising it as verified for input
