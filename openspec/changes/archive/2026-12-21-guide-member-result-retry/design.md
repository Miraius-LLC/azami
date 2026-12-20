## Context

A seated Result write uses a prepared seat and resolves the Team and Task before executing. Report history displays the Report ID, which consists of the original Command ID prefixed with `report:`.

## Goals / Non-Goals

- Help a Member check the recorded outcome and resubmit an unrecorded Result.
- Keep the refusal classification, exact-command reconciliation, and write authorization.

## Decisions

Use the existing scoped Report history command as the next command. In the localized explanation, tell Members to check every page for the Report ID. Show the existing exact-retry command for use after confirming the Result is absent and tell the Member to supply the original standard input. If the outcome cannot be confirmed, ask the coordinator to check the Command ID. Keep the potentially writing command in the message so that automated readers receive only the inspection command.

## Risks / Trade-offs

A Member whose seat has not recovered may be unable to read the history. The diagnostic gives that Member the Command ID to take to the coordinator.
