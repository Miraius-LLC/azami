## Decisions

- Use typed refusals for a registered Server mismatch and a conflicting URL setting. Report the settings that conflict with the requested Server and leave their values for the user to edit. A successful deletion does not choose a replacement Server. Keep reconciliation for enrollment that may have completed in its existing path.
- Reuse the setup step diagnostics for Windows. The hook installer and setup expose the same refusal, while uninstall continues to use the existing hook settings editor.
