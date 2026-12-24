## Decisions

- Reuse the existing Worker origin check and error classification. Keep reconciliation for pending enrollment in its existing path.
- Reuse the setup step diagnostics for Windows. The hook installer and setup expose the same refusal, while uninstall continues to use the existing hook settings editor.
