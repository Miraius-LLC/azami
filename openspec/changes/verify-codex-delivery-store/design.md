## Design

For a native Codex executable whose queue supports explicit Unix remotes,
locate the existing local daemon and issue a metadata-only thread read there.
Pin the queue command to that same socket. A matching missing-thread reply
is authoritative for that route. Bound the optional read at 150 ms. An
opaque executable wrapper can route its queue subcommand elsewhere. For
such wrappers, missing sockets, unsupported replies, and timeouts, preserve
the original queue invocation and the existing binding and admission checks.

Use the existing native-route deferral and attach a specific detail with a compatible base reason. Project it alongside the Member's observation while an open Task has the matching current seat and active deferral. Do not probe every pane during background observation or use this diagnostic as authorization evidence.

Drain child stderr and classify only recognized failures using fixed labels. Keep a spawned child's submission outcome uncertain. Queue exit status cannot establish a delivery receipt or authorize another input.

Unbound and unadmitted Message notices can use the existing deadline and
backoff for a missing Codex thread. Status lookups retain the retry cause
until the notice obtains input admission or reaches its deadline. The
sender gets a separate reason from the Message's recorded status.

Version the deferral as `delivery_deferred` v4 and the retry reason as
`message_notice_retry_scheduled` v2. Existing readers retain the compatible
base events while the reader gates prevent activation. No schema migration
is needed.
