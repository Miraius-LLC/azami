# 0009 — Object-first CLI

## Context

People and agents need to find an operation by the object they work on.
A mixture of bare verbs, implicit actions, and nested categories makes
that harder as the CLI grows. Herdr's top-level object groups and
object-local actions provide the model; its separate Advanced help
section keeps preparation visible without crowding routine work.

## Decision

- Put object names directly below `azami`, with verbs below each object.
  Object names must be nouns, not verbs such as `assign`.
  Use the project's domain vocabulary. Do not add a classification prefix
  such as `formation` between the executable and the object.
- Separate preparation and administration objects in help under Advanced.
  This is presentation, not another command level or authority boundary.
- Name a read of the caller's own Member context `member self`, with no
  identity or target arguments. Resolve that context from the caller;
  ordinary global display options remain available.
- A targeted Member read uses `member <member-id>`. This bounded read
  exception selects the displayed Member, never the acting identity. It
  shares the Team status projection and permissions; mutations retain verbs.
- Use Team for the coordinated execution of a Formation in public and domain
  vocabulary. The CLI object is `team`: `run` does not readily suggest the
  group of agents. Historical storage and wire names remain compatibility
  details, not a second public object. `team list` names the server-wide active
  Team directory, not the caller's memberships; the owning specification
  defines its explicit metadata permission separately from Team detail access.
- Agent operations belong to their objects: `task report` sends a Task report,
  and `member inbox` reads a Member's incoming work. Do not retain bare root
  report/inbox operations or exceptions for frequently used operations.

The [CLI conventions](../conventions/cli.md) own interface rules such as
parsing, output, and failures. The
[CLI organization change](../../openspec/changes/organize-cli-by-noun/proposal.md)
owns the command mapping and release-specific upgrade instructions. This ADR
sets the enduring shape, not those release-specific details.

The [Task rename](../../openspec/changes/rename-assignment-to-task/proposal.md)
owns the domain terminology change and its data and protocol implications.

The [Team rename](../../openspec/changes/rename-run-to-team/proposal.md)
owns its cutover, frozen data boundaries and targeted Member read. It also
reserves `member coordinator [team]` and `member list <team>`; their access
policy must be decided before implementation, independently of directory access.

## Alternatives

- **Prefix operations with `azami formation`.** This follows an internal
  classification but lengthens common commands before naming their target.
  Keep domain boundaries in the code without adding that command level.
- **Invent another name or a permanent alias for the category.** A shorter
  synonym still requires users to learn a second vocabulary and choose
  between equivalent entry points. Use domain objects directly.
- **Move the foundation down one level.** Putting server, Worker, and
  configuration under a foundation or administration command separates
  concerns but adds navigation depth. A help section supplies the same
  separation while keeping objects at the top level.
- **Keep `member current`.** `self` pairs directly with a named Member read
  and distinguishes the caller from a selected target.
- **Rename only the CLI to team.** This leaves Run and Team competing in
  domain explanations; use one vocabulary behind explicit compatibility adapters.
- **Use `whoami`.** It suggests an account or login identity and does not
  identify which object's context is being read. Object-local `member self`
  makes the Member scope explicit.
- **Keep bare report and inbox for brevity.** Rejected: naming the object
  consistently makes navigation predictable. Inbox belongs to Member because
  its incoming work spans Tasks; reports belong to Task. The explicit targeted
  Member read above remains a read syntax, not a bare root operation.

## Consequences

New command groups can follow one discoverable pattern. Help must distinguish
routine work from preparation. Changes to published syntax require clear
upgrade instructions in the owning OpenSpec change. CLI structure does not rename
`domain/formation`, change package boundaries, or grant new authority.
Existing executable spellings remain documented until their OpenSpec
migration is implemented; accepting this decision does not itself add
commands to the binary.
