## ADDED Requirements

### Requirement: Keep development versions distinct

Development manifests and workspace lockfile entries SHALL use the upcoming version with `-dev`; stable releases SHALL omit the suffix. The release guide SHALL require the next development version immediately after stable publication and before subsequent development work.

#### Scenario: Complete version 0.0.3
- **WHEN** version 0.0.3 has been published
- **THEN** a follow-up develop commit changes workspace versions to 0.0.4-dev without moving the published tag
