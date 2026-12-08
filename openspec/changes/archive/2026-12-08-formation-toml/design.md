## Context

A Formation defines how a team is organized. A Run seats Members in its Roles.
The parser accepts text supplied by the caller and returns an owned definition.

## Decisions

- Read the version header before decoding the version 1 fields. Use Serde to
  reject unknown keys at each level of the version 1 definition. Keep spans on
  values involved in validation so errors point to the relevant input.
- Use a Role ID to designate the coordinator. Each Role defines one Member
  seat. Member and session IDs are assigned when running the Formation.
- Default omitted Assignment lists to empty. The existing requirements on an
  actual Assignment still apply.
- Return a domain error with one-based line and column numbers. Use the TOML
  parser's location for decoding errors and the offending value's span for
  validation errors.
