# Work on an Azami Task

Run `azami member show` in your conversation to confirm your seat, including
after `/clear` or a conversation change. Use the delivered Team and Task IDs.
Run `azami --json task list --team TEAM` for scope, editable paths, and
acceptance. If work is missing, check your seat and ask your coordinator.
Never create replacement work or change services without authorization.

## Report evidence

Use `-k progress` for updates and keep working in this turn while you can.
When blocked on a reply, report what you tried and what you need, then end
the turn. If reporting fails, explain in the current conversation.

When all criteria are met, send one Result on stdin. Substitute the delivered
IDs and use a delimiter that does not occur in the body.

```sh
azami --json task write TASK --team TEAM -k result <<'AZAMI_REPORT'
[Replace with the outcome, checks run, failures or skips, and remaining issues.]
AZAMI_REPORT
```

In Codex, a command that cannot identify your window or connect probably ran
in the sandbox. Run it again outside the sandbox through the normal approval.
For a body, use the pipe below instead of a heredoc or file, so that
saved rules apply. Put the whole body in one pair of single quotes, and write
each `'` inside it as `'"'"'`. Omit `</dev/null`.

```sh
printf '%s\n' 'BODY' | azami --json task write TASK --team TEAM -k result
```

In PowerShell, pipe the report text to the same command. In JSON,
`result.report_id` confirms recording and `result.delivery_stage` describes
notification. End the turn after recording the Result. Read one Task's latest
Report with `azami task read TASK` or browse its history with `--history`.

## Read Messages and handle changes

Use `azami --json message read` for the latest Message or add `--history`.
Use `result.messages` for received bodies and IDs. Pipe replies to
`azami message write member 'id=SENDER_ID'` using `source_member_id`, or
send a new Message with `azami message write coordinator`. Ask your
coordinator to contact another Team. Use Task Results for work outcomes.

On cancellation or `task_already_closed`, stop work and reports for that
Task and check `azami task list --all`. Preserve authorized replacement
work. If input is awaiting confirmation, wait for the original delivery.
Follow error guidance. Before retrying, check recorded state and
keep the original IDs and Report body. For an uncertain Message write use
`azami message write --team TEAM -c COMMAND </dev/null` with no destination
(PowerShell: `@() | azami message write --team TEAM -c COMMAND`).

Use Azami to contact agents, keep credentials private, and match the
requested language. Respect scope, approvals, and other Members' work.
