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
