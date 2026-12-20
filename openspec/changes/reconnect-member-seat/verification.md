# Reconnect verification

## macOS

The candidate at `2506623b` ran with Herdr 0.9.5 and Claude Code 2.1.348.
A disposable SQLite Ledger, Server, Worker, Herdr session, home and
loopback model stub isolated the trial. The Operator credential stayed
with the fixture that created the Team. Claude received no Operator
credential. The model stub released the Bash tool call after the
replacement binding became current in the Server's picker.

- The coordinator's original Claude exited after SIGTERM. The fixture
  waited for exit and started a fresh Claude in the same pane. The
  replacement restored the coordinator with one `azami member reconnect`.
- The other Member's original Claude was terminated with SIGKILL. A
  fresh Claude in that same pane restored the Member with one reconnect.
  The same Team and Member IDs appeared in both successful replies.

The disposable integration test passed with exit 0. It exercised both
roles in one test case. Targeted crate checks on the same candidate
also passed:

| Check | Tests passed | Exit |
| --- | --- | --- |
| Herdr library tests filtered by `reconnect` | 4 | 0 |
| Worker library tests filtered by `reconnect` | 10 | 0 |
| Managed child protocol fallback test | 1 | 0 |

Earlier checks found two missing generated protobuf default fields and
a test socket whose containing directory was too permissive. Both were
fixed before the passing checks. The live fixture first used a Claude
socket directory outside the macOS provider's lookup path. After that
correction, the initial scripted native prompt did not start a CLI
tool call. The successful trial used a startup test prompt and matched
it across the loopback request's messages before releasing the tool
call.

## Linux

The targeted run passed 4 Herdr and 10 Worker reconnect tests, both
with exit 0. The Herdr checks included a live older launch followed by
an ended launch, eviction of that older live record, and the refusal
when the Herdr peer changes between reads.

The initial SQLite contract attempt stopped with exit 101 before
reconnect. Its fixture used a bind Event ID that did not identify the
reserved delivery generation. The fixture now uses the same Event ID
format as the existing delivery tests.

The corrected contract passed on SQLite and PostgreSQL 19, 1 test each
with exit 0. It verified that the writer refused a different pane, a
different Herdr generation, missing or inconclusive history, a live
source and two eligible Teams without a selection. Two competing
commands produced one placement move. The unadmitted notice was handed
off and the admitted notice was not replayed. The recorded successor
could look up the result without old evidence, while another caller or
intent received no outcome.

## Managed reconnect review follow-up

On macOS the managed host regression held the first write reply,
dropped its waiter, started a lookup with the same Command ID, and
released the original reply before the lookup reply. On `63cbd8f9` it
failed at the lookup assertion because the write reply reached the
lookup waiter (one failed, exit 101). On `d1a3773d` it passed.

Five focused tests passed on the fixed build (exit 0):

- The late managed write reply cannot answer the lookup.
- A new child supports the existing older protocols and refuses version 4.
- A host with a version 4 child falls back to version 3.
- The CLI preserves the original Command ID and uncertain result after
  an empty reply. English JSON and Japanese terminal output advise
  updating the Worker, and success includes the open Task command.
- The local Worker socket fixture keeps the original ID for lookup
  after losing the first reply.

The first fixed CLI test run used JSON output to check a Japanese
message. JSON uses English diagnostics. The fixture now checks Japanese
terminal output, and the complete focused set passed with that assertion.
