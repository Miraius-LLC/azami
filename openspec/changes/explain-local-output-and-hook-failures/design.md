## Context

The Task result renderer already has the command ID after a successful RPC. Hook settings preparation and publication have separate failure points.

## Decisions

Construct output diagnostics only after a successful response and use its existing success summary with terminal-safe identifiers. Preserve exit 74 and unsafe retry classification. Inspect a created, closed, or canceled Task with Team status, and a submitted Report with Task read.

Retain typed provider and failure information through hook settings preparation and publication. Describe invalid JSON, permissions, contention and concurrent edits without including configuration content or raw system errors. Retain the existing error codes, non-retry classification and partial-update explanation.

When Team creation succeeds, retain the new Team ID and Command ID through publication. Inspect that Team with explicit Operator authority. A Member without Operator credentials can give the recorded ID and command to the Operator.
