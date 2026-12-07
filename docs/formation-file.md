# Formation file

A Formation file is a TOML definition of the Roles available in a Run and
the defaults for its Assignments. Each Role gives a Member a place in the Run.
The definition can be read without starting a Run or seating Members.

## File structure

| Field | Type | Meaning |
| --- | --- | --- |
| `version` | Integer | Required format version. Use `1`. |
| `id` | String | Required Formation ID. Use a nonblank value. |
| `coordinator` | String | Required ID of the Role that assigns work and receives reports. Match a Role ID exactly. |
| `[[roles]]` | Array of tables | At least one Role. Give each Role a unique, nonblank string `id`. |
| `[assignment_defaults]` | Table | Optional defaults for Assignments created in a Run. |
| `assignment_defaults.touching` | Array of strings | Files a Member may change. An empty list means read-only work. |
| `assignment_defaults.acceptance` | Array of strings | Default acceptance criteria. Each Assignment needs acceptance criteria before it can close. |

Put `version`, `id`, and `coordinator` at the root, above the tables.
Either defaults array can be omitted. An omitted array is empty, including
when the entire defaults table is omitted. Unknown keys are rejected at
the root and in both kinds of table.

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

The coordinator assigns work to an implementer and a reviewer. The
Assignment defaults name the file in scope and the acceptance criteria
for the work.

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
