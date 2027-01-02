# Tasks

- [x] Reproduce the loss with a receiver that drops input past both limits and reports success.
- [x] Put the limits in the Claude Code runtime definition.
- [x] Record the handoff time and count input by receiving process.
- [x] Hold Messages, Reports, and notices, and wake them when the receiver reads.
- [x] Hold Tasks and cancellations at the higher limit.
- [x] Cover lost starts, missing hooks, unknown outcomes, reconnects, and process exit.
- [x] Resume by itself after every start was lost, at any number of unread inputs.
- [x] Use room only after a successful claim, and keep other windows' Tasks moving.
- [x] Name the recipient's full window as the reason in the sender's list and Task status.
- [x] Verify delivery across an open question with a current Claude Code window.

Input that a reconnecting Worker finds in the conversation is recorded as handed
off without a process. It counts toward neither limit. It has usually been read.
