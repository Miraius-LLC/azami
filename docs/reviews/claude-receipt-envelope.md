# Claude Code receipt envelope verification

On 2026-12-15, an operational comparison showed a recorded Receipt with
Claude Code 2.1.346 and missing Receipts with 2.1.347. That comparison
did not capture what the hooks received. The
[upstream changelog](https://github.com/anthropics/claude-code/blob/main/CHANGELOG.md#21347)
does not document a change to the cross-session envelope or to
`UserPromptSubmit` for socket input.

## Isolated verification

Use the two installed Claude Code versions with separate temporary homes,
a private `--messaging-socket-path`, and a loopback Messages API stub. The
stub returns a short text response. It can hold the first response open
while a second socket message arrives. Start each session on a PTY and
capture the event name and synthetic prompt in its `UserPromptSubmit`
hook. The native message uses the existing `type: user`, `session_id`,
and `message.content` fields. No model service received a request.

| Claude Code | Idle socket input | Socket input while a turn is held |
| --- | --- | --- |
| 2.1.346 | One prompt hook with the original envelope | No hook while queued. One hook with the original envelope after the first turn. |
| 2.1.347 | One prompt hook with the original envelope | No hook while queued. One hook with the original envelope after the first turn. |

Both versions also passed through a deliberately varied envelope with an
alternate opening attribute and a newline after the closing tag. The
same idle and queued checks preserved that form. The previous Azami hook
failed to forward it even though Claude Code ran the hook. The regression
fixture covers this shape, and its companion test checks that quoted,
nonterminal, and incomplete frames are ignored. Azami still validates the
original Delivery, session, and correlation digest before recording a
Receipt. The cause of the operational missing Receipts remains unverified.
