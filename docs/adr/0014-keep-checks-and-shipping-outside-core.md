# 0014 — Keep checks and shipping outside Azami core

**Status** Accepted.

## Decision

Azami core owns coordination between agents, including Teams, seats, Tasks,
Messages, Delivery, and the Ledger that records them. Members may report the
checks they ran and the results as ordinary Task evidence.

Repositories and their tools own check capacity and scheduling, CI, Git
integration, and shipping. A coordinator can accept a Result and close a Task
without an integration record. If Azami ever handles shipping, it belongs in
a separate shipping plugin. Each repository chooses whether to use it
through its own settings.

This supersedes the check scheduling, Candidate acceptance, and Integration
plans in [ADR 0007](0007-phase-1-scope-and-central-server.md) and
[ADR 0008](0008-separate-formation-from-integration.md). Existing code and
release tooling remain in place. The [v0.0.3 roadmap](../roadmap/v0-0-3.md)
defines the product milestone.
