## Decision

Extract explicit `-c` and `--config` options from the existing Codex
arguments before the positional separator. Pass their values in order
after Azami's default App Server options. Keep the original Codex
arguments for the TUI and let Codex parse its configuration values.
A named profile is a distinct Codex configuration layer. Translating
it into CLI overrides would alter its precedence.
