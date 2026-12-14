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
- Name a read of the caller's current object context `current`, with no
  identity or target arguments. Resolve that context from the caller;
  ordinary global display options remain available.
- The only short top-level operation exceptions are `report` and `inbox`.
  Agents repeatedly use these two unambiguous operations; adding command
  words would lengthen each interaction without clarifying its purpose.
  Adding another exception requires amending this ADR.

The [CLI conventions](../conventions/cli.md) own interface rules such as
parsing, output, and failures. The
[CLI organization change](../../openspec/changes/organize-cli-by-noun/proposal.md)
owns the command mapping and release-specific upgrade instructions. This ADR
sets the enduring shape, not those release-specific details.

The [Task rename](../../openspec/changes/rename-assignment-to-task/proposal.md)
owns the domain terminology change and its data and protocol implications.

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
- **Use `whoami`.** It suggests an account or login identity and does not
  identify which object's context is being read. Object-local `current`
  states that scope and can be used consistently across objects.
- **Require two words for every operation.** Uniform depth would lengthen
  report and inbox interactions. Keeping these two exceptions preserves
  brevity without making bare verbs the default.

## Consequences

New command groups can follow one discoverable pattern. Help must distinguish
routine work from preparation. Changes to published syntax require clear
upgrade instructions in the owning OpenSpec change. CLI structure does not rename
`domain/formation`, change package boundaries, or grant new authority.
Existing executable spellings remain documented until their OpenSpec
migration is implemented; accepting this decision does not itself add
commands to the binary.
