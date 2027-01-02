# Design

## The receiver's limits

Isolated trials with Claude Code 2.1.358 on 2027-01-02 used a stand-in model
and a question left open.

| Limit | Result | Runs |
| --- | --- | --- |
| Unread input | The official documentation states 50. Input past it was dropped while the socket write succeeded. | 1 |
| Burst from one sender | 30 of 40 were kept. | 5 |
| Refill | 5, 5, 10, 10, and 15 of 30 were kept after 10, 10, 20, 20, and 30 seconds: one every 2 seconds. | 5 |
| Reading order | Oldest first. One start hook ran for each input, including input read together. | 1 |

Every Azami delivery counts as the same sender. The limits that Azami applies
are in the Claude Code runtime definition, below both measured limits.
Messages, Reports, and notices wait at 30 unread. They go out 25 at once, then
one every 2.4 seconds. Tasks and cancellations wait at 45 unread and have three
more places in a burst. The remaining room covers input from other tools and
Tasks that have no outcome yet.

The applied rate is slower than the measured one, so Claude Code regains its
whole burst within six minutes of any handoff pattern that Azami allows. The
Server can forget older handoffs without exceeding the measured limits.

## Counting

The receiving process owns the queue. Windows, seats, and Teams share it, and
a seat can move between them. The socket handoff already records the process.
The Worker observes the same launch digest for the window before an offer.
When it does not, the Server uses the process that last accepted input there.

The existing start-unconfirmed rows hold the handoff time. Input without a
sending Member also gets a row, with nobody to notify. The Server reads the
backlog once for each window in a dispatch pass, and it needs no new table,
column, or in-memory state that a restart could lose.

Input whose outcome is unknown counts as well. It may be in the queue.

## Recovering from lost evidence

- The receiver reads in order. A start therefore shows that everything handed
  off before it has left the queue. Those rows keep their notices.
- After 30 minutes without a handoff, a held receiver gets one more input, at
  any number of unread inputs. Its start releases the others. A window that can
  read again therefore resumes within 30 minutes without anyone's help.
- This probe can be lost, so it is a Message, Report, or Task, whose sender is
  notified when the process ends without a start. A notice or cancellation goes
  only after 60 minutes, when nothing else was there to go first. Otherwise a
  cancellation could hold the Tasks behind it forever.
- A window that shows a question gets no probe. It reads nothing, and a probe
  every 30 minutes would fill its queue overnight.
- A process that never reported a start has no start hook. Its unread count is
  meaningless, so only the rate limit applies.

A recorded start wakes held input. The rate limit and the 30 minutes reserve
one time in the Node's existing dispatch retry. A held Task is checked by the
existing one-second recovery scan. A full window does not keep that scan at its
position, so Tasks for other windows continue. A wait for the rate limit does,
because it ends within seconds and a whole scan can take minutes.

Room is checked before the claim and used after it succeeds. A seat whose
conversation no longer matches the window cannot use the room of another Team.

### Seeing an open question

Each row is one trial with Claude Code 2.1.358 in a Herdr window.

| Screen | Activity from Herdr |
| --- | --- |
| A question with choices | `blocked` |
| Permission to use a tool | `blocked` |
| Approval of inbound input in a `bypassPermissions` window | `idle` |

Reading `idle` as an empty queue was considered and rejected because of the last
row. Claude Code still holds input there. Only `blocked` is used, to withhold a
probe.

Ordinary windows report no activity. A question left open there for about 10
hours fills the queue through probes. Each later probe is lost, one every 30
minutes, and its sender is notified when the process ends.

A person's own prompt would show sooner that a window reads again. Its hook
reaches the Worker, which forwards it to the Server only for one Claude Code
version in Herdr windows. Using it needs a new path, which this change leaves out.

## Telling the sender

Dispatch remembers each pane whose unread input holds Messages or Tasks. The
existing reason fields read that memory, so the Ledger does not change. A start
clears it and the next pass restores it for panes that are still full. A wait for
the rate limit lasts seconds and gives no reason.

## Alternatives

- **Submit dropped input again.** Nothing on the socket distinguishes dropped
  input from input that waits. Submitting again could run work twice.
- **Read the conversation file to find dropped input.** Its format is not
  documented, and the file can be large.
- **Count only what arrived since the window was last idle.** An approval dialog
  also looks idle.
- **Stop at 45 unread until a start arrives.** When every start was lost, no new
  input means no new start, so delivery never resumed.
- **Raise Azami's own limit.** The receiver drops the input, not Azami.
