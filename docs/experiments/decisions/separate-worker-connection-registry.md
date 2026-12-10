+++
date = "2026-12-11"
area = "Server"
title = "Separate the Worker connection registry from RPC transport"
status = "Adopted"
experiment = "Move WorkerConnections, its observation state, and its subscriptions into workers/registry.rs. Keep the existing worker transport and its admission mutex in workers.rs."
result = "Generation checks, mutex scopes, subscription drop, and durable write callbacks retain their original order. Performance: not measured."
reason = "The file boundary makes connection state easier to review. The transport still owns authentication, admission, and orchestration of Worker RPCs."
+++

The registry keeps the same two mutexes and retains the existing
generation check when a subscription is dropped. Moving the state
and its methods together preserves their access to private fields.
The dispatch method keeps its existing deferral write and releases
the connection lock before awaiting that write.

## Verification

Compare the registry implementation and the RPC method bodies with
revision `7bc0725`. Allow import, visibility, and formatting changes
at the new module boundary. The registry acquires and releases its
mutexes in the same blocks, and each RPC takes the admission mutex at
the same point. In particular, `dispatch_assignment_offer` releases the
connection lock before awaiting the durable deferral write.
`current` rejects a mismatched generation before checking its deadline,
and dropping a subscription still disconnects only its own generation.

Run the existing Worker tests with
`cargo test --locked -p azami-server --lib workers::`.
`only_the_current_subscribed_worker_receives_offers` exercises subscription
replacement and drop.
`worker_observation_transport_reuses_projection_and_fences_old_generations`
exercises stale-generation rejection, and
`failed_admission_commit_does_not_start_the_next_permits_lease`
checks the ordering between the durable write and lease tracking.
The test bodies are unchanged.
