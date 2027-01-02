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
- After 30 minutes without a handoff, a held receiver gets one more input. Its
  start releases the others. These single inputs also stop at 45.
- A process that never reported a start has no start hook. Its unread count is
  meaningless, so only the rate limit applies.

A recorded start wakes held input. The rate limit and the 30 minutes reserve
one time in the Node's existing dispatch retry. A held Task is checked by the
existing one-second recovery scan.

## Alternatives

- **Submit dropped input again.** Nothing on the socket distinguishes dropped
  input from input that waits. Submitting again could run work twice.
- **Read the conversation file to find dropped input.** Its format is not
  documented, and the file can be large.
- **Raise Azami's own limit.** The receiver drops the input, not Azami.
