# Design

Keep the existing read-only watch on the verified dedicated listener while
its loaded-thread inventory is ambiguous. A thread-close notification
triggers a fresh inventory request. Match replies to that request so a
late reply from an earlier check cannot publish readiness.

Use the notification only as a wakeup. Qualify the original conversation
using the existing listener, peer, window and sole-thread checks, and
repeat the input guard on the submitting connection. This avoids relying
on the next periodic snapshot when the listener can signal readiness.
