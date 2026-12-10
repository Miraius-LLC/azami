# Formation file

A Formation file defines the Roles available in a Run and names the
coordinator. A Member occupies a Role when seated. The definition can be
read without starting a Run or seating Members.

## File structure

| Field | Type | Meaning |
| --- | --- | --- |
| `version` | Integer | Required format version. Use `1`. |
| `id` | String | Required Formation ID. Use a nonblank value. |
| `coordinator` | String | Required ID of the Role that assigns work and receives reports. Match a Role ID exactly. |
| `[[roles]]` | Array of tables | At least one Role. Give each Role a unique, nonblank string `id`. |
| `[assignment_defaults]` | Table | Optional proposed defaults stored with the Run definition. |
| `assignment_defaults.touching` | Array of strings | Suggested repository-relative paths for the Assignment scope. |
| `assignment_defaults.acceptance` | Array of strings | Suggested acceptance criteria for an Assignment. |

Put `version`, `id`, and `coordinator` at the root, above the tables.
Either defaults array can be omitted. An omitted array is empty, including
when the entire defaults table is omitted. Unknown keys are rejected at
the root and in both kinds of table.

The v0.0.2 CLI uses the arguments supplied to `azami assign`. Supply
`--acceptance` when creating every Assignment and repeat it for multiple
criteria. Supply `--touching` for each editable path. Omitting
`--touching` leaves the Assignment's edit scope empty, even if the
Formation file contains suggested paths.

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
when creating an Assignment from the CLI.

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

[assignment_defaults]
touching = ["src/lib.rs"]
acceptance = ["Describe the behavior change", "Run the relevant tests"]
```

## Read validation errors

Errors show a line number, a column number, and a message in English.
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
