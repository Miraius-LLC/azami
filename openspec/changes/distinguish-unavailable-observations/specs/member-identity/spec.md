## ADDED Requirements

### Requirement: Distinguish missing identity evidence from a changed identity

The Server SHALL return a temporary observation refusal if an owned Member's identity cannot be checked due to a gap in observations. A confirmed identity mismatch SHALL remain an authority refusal. The Picker SHALL display a missing local conversation as unverified even if the Server has a known conversation for the same window.

#### Scenario: Owned Member observation has a continuity gap

- **WHEN** a Member request or final write check cannot verify the owned window due to an observation gap
- **THEN** the Server returns an unavailable error without granting authority based on old evidence

#### Scenario: Local conversation is unverified

- **WHEN** the Picker cannot verify the local conversation for a window with a known Server binding
- **THEN** it displays the session as unverified and disallows seating with that binding
