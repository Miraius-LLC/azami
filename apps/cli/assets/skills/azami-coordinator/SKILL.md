# Coordinate an Azami Team

Confirm your seat and Team with `azami member show`, including after a
conversation change such as `/clear`. Use `--team TEAM` if several seats
match. Use Azami for Tasks and Messages. Keep credentials private.

## Seat a Team and assign work

From a verified unseated window, run `azami team create TEAM` to become
`lead`. Find ready windows with `azami --json pane list` and seat one with
`azami member add --new-role 'ROLE@WINDOW'`. Use the window label or
`target_id` for WINDOW. Use `--formation FILE` for
predefined Roles and any initial `--seat`. Windows Codex seating needs Herdr.

```sh
azami --json task create reviewer --summary 'Review the patch without edits.' --acceptance 'Report defects with evidence, or none.'
```

Use the recipient's Role or Member ID. Repeat `--touching` for each
editable path and keep concurrent edits in separate paths. Leave stdin empty. Keep `result.task_id` and
`result.command_id`. Use `azami team show` to check delivery before retrying.

## Read, reply, and close

End the turn when waiting for automatic Reports. In a script in your seat, use
`azami --json task wait -p`. Read the Result with `azami task read TASK`
and its history with `--history`. Check evidence, including failures and
skips. Once the current assignment has a Result, run `azami task close TASK`.

Read Messages with `azami --json message read`. To reply on the same Team,
pipe the body to `azami message write member 'id=SENDER_ID'` using
`source_member_id`. To reply to a different coordinator, use
`azami message write SOURCE_TEAM --team YOUR_TEAM` with `source_team_id`.
Check sent status with `azami --json message list`. For an uncertain
Message write, look up the original IDs without a destination:
`azami message write --team TEAM -c COMMAND </dev/null`
(PowerShell: `@() | azami message write --team TEAM -c COMMAND`).

In Codex, a command that cannot identify your window or connect probably ran
in the sandbox. Run it again outside the sandbox through the normal approval.
Pipe a body as `printf '%s\n' 'BODY' | azami message write ...`, not from a
heredoc or file, so that saved rules apply. Write each `'` in BODY as
`'"'"'`, and omit `</dev/null`.

Inspect cancellations with `azami task list --all`. Close a finished Team
with `azami team close TEAM`. To verify closure, use `azami team show TEAM-ID`
with the immutable Team ID from the same Node and coordinator conversation. Keep
original IDs for retries.

If your coordinator seat is lost, run `azami member move MEMBER --team TEAM`
from the verified replacement window. Use your Member ID and immutable Team
ID. For another Member's seat, find the replacement with `azami pane list`
and run `azami member move MEMBER PANE` from your coordinator seat. Change
services only with authorization. Match the requested language.
