# Formation file

A Formation file defines the Roles available in a Team and names the
coordinator. A Member occupies a Role when seated.

From a verified, unseated window, `azami team create NAME` creates a
Formation with ID `NAME` and one Role, `lead`, and seats that window as
Member `lead`. Add more Roles and Members with `azami member add --new-role`.

To use a custom definition, run `azami team create NAME --formation FILE`.
Without an explicit coordinator `--seat`, Azami seats the current verified
window as Member `lead` in the definition's coordinator Role. Use
`--seat ROLE=MEMBER@LABEL` with `--formation` to choose explicit initial seats.
Use `azami --json pane list` to find an eligible window label or target ID.

## File structure

Starting with v0.0.3, use `[task_defaults]` for Azami Task defaults.
The file format remains `version = 1`. Follow the
[coordinated upgrade](operations/upgrade-v0-0-3.md) and resolve unknown
creation outcomes with the original file before editing it. Then replace a v0.0.2
`[assignment_defaults]` table with `[task_defaults]`; files without that
table need no change. The old key is rejected with its line and column
and a correction in both human-readable and JSON CLI diagnostics.

| Field | Type | Meaning |
| --- | --- | --- |
| `version` | Integer | Required format version. Use `1`. |
| `id` | String | Required Formation ID. Use a nonblank value. |
| `coordinator` | String | Required ID of the Role that assigns work and receives reports. Match a Role ID exactly. |
| `[[roles]]` | Array of tables | At least one Role. Give each Role a unique, nonblank string `id`. |
| `[task_defaults]` | Table | Optional proposed defaults stored with the Team definition. |
| `task_defaults.touching` | Array of strings | Suggested repository-relative paths for the Task scope. |
| `task_defaults.acceptance` | Array of strings | Suggested acceptance criteria for a Task. |

Put `version`, `id`, and `coordinator` at the root, above the tables.
Either defaults array can be omitted. An omitted array is empty, including
when the entire defaults table is omitted. Unknown keys are rejected at
the root and in both kinds of table.

The CLI uses the arguments supplied to `azami task create`. Choose a
recipient by Role or Member ID, or omit it when exactly one other Member is
eligible. Repeat `--acceptance` to
record any acceptance criteria and `--touching` for any editable paths.
When omitted, these lists are empty even if the Formation file suggests
values.

## Minimal example

This Formation has one Role, which also serves as the coordinator.

```toml
version = 1
id = "solo-review"
coordinator = "lead"

[[roles]]
id = "lead"
```

## Code review example

The coordinator can assign work to an implementer and a reviewer. The
definition records suggested paths and criteria. Pass them as arguments
when creating a Task from the CLI.

```toml
version = 1
id = "code-review"
coordinator = "lead"

[[roles]]
id = "lead"

[[roles]]
id = "implementer"

[[roles]]
id = "reviewer"

[task_defaults]
touching = ["src/lib.rs"]
acceptance = ["Describe the behavior change", "Run the relevant tests"]
```

## Read validation errors

If Team creation rejects the file, correct it before trying to create the
Team again. Errors show a line number, a column number, and a message in English.
Both numbers start at 1. Use them to find the reported key or value.
For example, changing the first line of either example to `version = 2`
produces this error.

```text
line 1, column 11: unsupported Formation version 2; expected 1
```

Column 11 points to the `2`. For well-formed TOML, an unsupported integer
version is rejected before the fields for version 1 are checked. Use version
1 with the fields described above. For a duplicate Role ID, the location
points to the second occurrence. For an unknown key, check the spelling and
which table contains it.
