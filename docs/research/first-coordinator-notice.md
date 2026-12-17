# First coordinator notice

After Team creation is confirmed, the open Herdr picker offers one localized
prompt to its captured opening pane. The prompt names the Worker that
created the Team, identifies the Team by name and ID, and points to
`azami member show` and `azami skills show coordinator`. If the user has
given no work yet, it asks the coordinator to ask what to do.

Keep the provider host used to verify the opening pane and session. Check
the captured session on one connection, then submit on a fresh connection
to the same socket.
[Herdr's socket API](https://herdr.dev/tui/docs/socket-api/) provides
`agent.prompt`. The installed 0.9.5 schema has no expected-session parameter
for this operation, so the snapshot check is separate from submission.
Treat the reply as Herdr acceptance. A missing reply does not verify input
or a turn start.

Show Team creation separately from prompt acceptance. If the prompt cannot
be confirmed, ask the user to have the agent in this pane read the coordinator
skill. Send nothing until creation is confirmed, including when the original
result requires a read-only lookup in the open popup. The popup makes only
one attempt. Server, Ledger, protocol, Worker, and CLI creation stay outside
this change, as do reopening a closed popup and sending to another pane.
