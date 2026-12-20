This checklist records the implementation before the code-only cutover.
The active specification retains the local forget operation.

## 1. Local Operator credential management

- [x] 1.1 Add scoped Client save and removal through the existing credential store. Test keyring and protected file behavior with isolated fixtures.
- [x] 1.2 Add setup help, hidden stdin, and secret-free results. Preserve terminal-only saved Operator credential selection and explicit input precedence.
- [x] 1.3 Document usage and run the workspace check.
- [x] 1.4 Verify keyring availability changes, independent forget outcomes, and unresolved reference refusal.
- [x] 1.5 Verify fallback cleanup only after a confirmed keyring write, unknown file location during forget, and terminal-only lookup in configuration explanation.
