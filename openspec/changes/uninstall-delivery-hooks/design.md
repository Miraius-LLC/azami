## Context

The receipt hook lives in each provider's `UserPromptSubmit` settings.
Both commands work with the parsed provider JSON and can reformat it.

## Decisions

- Validate both settings files and prepare both edits before writing
  either. Edit the parsed settings, preserving unrelated values.
  Both commands reject malformed receipt hook groups or handlers and
  ambiguous receipt hook commands before either write.
- Recognize the existing Azami command forms for compatible removal.
  Prune containers emptied by the removal. Keep unrelated settings and
  hooks, including edits made after installation. Do not retain installation
  metadata or save another copy of provider configuration.
- Stage changed file contents in the destination directory, verify the
  source still matches the inspected version, and atomically publish
  the new bytes. Report a partial failure if the second provider's
  write fails after the first provider's write succeeded.
