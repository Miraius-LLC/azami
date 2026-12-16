# Claude Code managed admission probe

## Decision

Keep the dedicated managed Member authority and Delivery path disabled
for Claude Code 2.1.348. The separate after-exit proposal uses ordinary
seating and Delivery only after the existing provider verifies the current
binding. The parent and startup proof worked in a disposable terminal.
The available local messaging socket identified a current
UUID in the tested cases. It did not fence a retired attachment when
Claude returned to that UUID. The probe found no supported runtime
operation that would hold the same attachment through an Azami commit.
The user's manual clear, resume and exit remain available.

## Fixture and evidence

The trial ran on macOS with the stock Claude Code 2.1.348 executable,
a private PTY, synthetic settings in a disposable home, and loopback
model responses. A process sandbox denied outbound IP connections
outside loopback. Only the private TUI received test UI commands. The
fixture did not use Herdr, a deployed Worker, an account credential,
or real inference. It counted native hook events and checked the
fixture transcripts and loopback model requests.

The shell parent started one foreground child with a chosen
`--session-id`. Its startup hook reported the chosen ID before a
user-prompt event. The parent waited for `/exit` to return status 0
and stayed in the same controlling terminal. There was no automatic
start. An explicit fixture signal launched a second child with a
different chosen ID, which also reported the expected startup identity
before a prompt. The parent gave up and reclaimed the terminal
foreground process group. The replacement inherited a resize from
34×112 to 30×90. One idle Ctrl-C left the replacement running and
a subsequent `/exit` returned 0. This was a shell fixture, not a
verification of product-side launch provenance or cleanup.

## Four orderings

| Ordering | Observed evidence | Limit |
| --- | --- | --- |
| Switch first | Connected to the old messaging socket, completed a real `/clear`, confirmed the new session with a control prompt, then sent an envelope carrying the old UUID. The marker appeared in neither session's submit hooks or transcripts and made no model request within the observation window. Three additional switch-first trials omitted SessionStart, exited its clear handler with code 2, or used a clear handler with a one-second time limit and deliberately slow work. The new session could still take a control prompt and the stale marker stayed absent. | These were observations of the tested messaging envelope, not an Azami Execute gate. |
| Input accepted first | The old UUID's marker was accepted before clear and the old turn completed. After clear, the new session accepted its control prompt. A stale send after that switch produced no matching hook, transcript entry or model request. | Finishing an ordinary input before switching does not establish a runtime hold through a later Ledger commit. |
| COMMIT reply lost | A disposable SQLite writer prepared an old-placement row. The client sent the commit instruction and did not read an acknowledgement. Claude completed clear in both cases. From the caller's view both results were unknown. An independent SQLite read found one committed row in the commit branch and zero in the branch whose writer exited before executing COMMIT. | The fixture used a real SQLite transaction next to a real Claude TUI. It had no provider-to-Ledger admission, so it cannot establish an order across the two systems. |
| Runtime or Worker disconnect | Closing an empty socket produced no prompt. Sending a native envelope then closing without reading a response still produced a submit hook and saved transcript. Exiting Claude closed a separate open socket and subsequent connection was refused. With a staged SQLite write and no commit instruction, the fixture closed the channel and observed an explicit rollback and zero rows. | Socket close alone cannot establish no input or no commit. The SQLite child modeled the database side of a Worker disconnect. No product Worker admission or Member Execute ran. |

The switch-first TUI then ran `/resume` back to its original saved UUID.
Claude reported a resume of that UUID, and a new envelope addressing the
original UUID reached the original session. The socket inode was unchanged.
The envelope had a UUID and text but no non-reusable attachment generation.
This is a negative result for using UUID matching to prove a current
attachment after it has been retired. Startup reports and socket identity
also provide no transaction boundary for a new Member Prepare or Execute.

## Reproduction

Use a fresh isolated home, a local mock Messages endpoint, an interactive
Claude Code process with an explicit messaging socket, and hooks that record
only event kind, source, and synthetic marker identity. Use a distinct input
marker per ordering. Compare submit hooks, both synthetic session transcripts
and model requests after a verified clear. Resume the original conversation
and repeat the old-UUID envelope. For the lost-reply branches, use separate
throwaway SQLite databases and an independent observer. Release the fixture
writer by explicit rollback or child exit. No deadline served as a release
of a transaction or authorization. Clean up all fixture children.

For an enablement test, a supported Claude runtime must first supply an
attachment-scoped admission that covers enqueue and a real Member Execute.
Then test switch-before-Execute, Execute-before-switch, lost commit reply,
and disconnect with explicit commit or rollback evidence or a durable fence
against any later old commit. A new Prepare after returning to the old UUID
must fail. Neither the parent experiment nor the SQLite outcome test
satisfies that enablement test.
