## ADDED Requirements

### Requirement: Close enrollment authority during backup recovery

Planned replacement MAY reuse a verified final registry. Recovery from
a backup outside that handoff SHALL keep authorization, subscriptions,
and activation closed until the deployment Operator resets restored
enrollment authority.

#### Scenario: Restore an old backup and then restart

- **WHEN** a Server recovers from a backup that may predate a revocation and is restarted before reset
- **THEN** the gate remains closed and restored credentials and pending attempts cannot authorize requests
- **AND** reset invalidates restored authority and requires fresh approval for Worker and enrolled Operator devices
