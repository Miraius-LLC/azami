## Design

When the Worker resolves a protected local daemon socket, issue a
metadata-only thread read there and pin the queue RPC to the same socket.
A matching missing-thread reply is authoritative for that route. Bound
the optional read at 150 ms. If no local daemon alias exists, use the
executable's stdio app-server. Preserve the existing binding and
admission checks when a probe is unavailable or inconclusive.

Use the existing native-route deferral and attach a specific detail with a compatible base reason. Project it alongside the Member's observation while an open Task has the matching current seat and active deferral. Do not probe every pane during background observation or use this diagnostic as authorization evidence.

Record a fixed diagnostic category when the queue RPC fails or its reply is unavailable. Preserve the uncertain submission outcome. A queue reply cannot establish a delivery receipt or authorize another input.

Unbound and unadmitted Message notices can use the existing deadline and
backoff for a missing Codex thread. Status lookups retain the retry cause
until the notice obtains input admission or reaches its deadline. The
sender gets a separate reason from the Message's recorded status.

Version the deferral as `delivery_deferred` v4 and the retry reason as
`message_notice_retry_scheduled` v2. Existing readers retain the compatible
base events while the reader gates prevent activation. No schema migration
is needed.
