## 1. Implementation and verification

- [x] 1.1 Exercise install and removal in isolated provider homes. Assert JSON equivalence, no-op behavior, and refusal to write either file when one is malformed.
- [x] 1.2 Implement ownership-checked JSON edits, per-file atomic publication, and the localized `azami uninstall hooks` entry point.
- [x] 1.3 Update the CLI and shell integration documentation. Run the focused tests, workspace check, and strict OpenSpec validation.
- [x] 1.4 Use a copy of an existing provider configuration for an install and uninstall round trip. Compare both normalized JSON files and verify that unrelated hooks are unchanged.
