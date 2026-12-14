# Worker pairing implementation verification

Verified on macOS ARM64 on 2026-12-14. All enrollment checks used synthetic
credentials and disposable server/configuration fixtures. Existing running
services and user configuration were not changed. No commit or push was made.

## Implementation and dependencies

Pairing writes the localized labels and the undecorated input to terminal
stdout, flushes it, then writes secret-free join guidance to stderr. The
origin is canonicalized and shell-quoted with the existing CLI helper.
JSON and redirected stdout still reject before Operator input or issuance.

Join alone selects hidden input when stdin is a terminal. The Unix branch
uses `rustix` termios and nonblocking reads on the selected stdin, Tokio
signal handling, and a restoration guard. It preserves canonical editing
and Enter/EOF behavior, suppresses echo, and restores terminal modes and
file flags on success, cancellation, and handled errors. Unfinished input
is discarded before returning the terminal to the shell. Input failures
never fall back to visible entry or start enrollment. JSON suppresses prose
prompts. Pipes and files use the previous bounded first-line reader, now
exposed to unit tests through a private generic helper. Pairing and revoke
still use that reader.

Direct dependencies added to `azami`:

- `rustix` 1: safe Unix terminal and descriptor operations without unsafe
  project code or opening `/dev/tty`. PTY/process features are test-only.
  Tokio's current generic FD registration requires unsafe code, so the
  implementation instead uses nonblocking reads with cancellable waits.
- `zeroize` 1: clear the temporary terminal input buffer on every exit.

Both already existed in Cargo.lock; no package version was added or changed.
`cargo deny --locked --config .config/deny.toml check licenses advisories`
passed with exit 0, satisfying ADR 0005's license/advisory requirement.

## Executed checks

| Check | Result |
| --- | --- |
| `mise run check`, final run | Exit 0; 578 Nextest tests passed, 29 skipped; formatting, Clippy, boundaries, OpenSpec and documentation checks completed. Generated protocol doctests retain 24 ignores. |
| `mise exec -- .config/openspec-ci validate --all --strict` | Exit 0; 37 items passed. Existing informational archive-order messages remain. |
| `mise exec -- cargo test -p azami --test worker_pairing` | Exit 0; 5 tests passed. Final workspace check also ran the extended cases. |
| `mise exec -- cargo test -p azami --test cli_smoke pairing_terminal_output_and_terminal_or_pipe_join_preserve_enrollment` | Exit 0; English/Japanese terminal and piped enrollment, protected persistence, rejected reuse preserving files, and piped Operator revoke passed. |
| `mise exec -- cargo test -p azami-cli --lib` | Exit 0; 44 tests passed before the additional typed-input classification case; that case also passed in the final workspace check. |
| `mise exec -- cargo test -p azami --bin azami` | Exit 0; 11 tests passed, including redirected-input boundaries. |
| English/Japanese `worker pairing --help` and `worker join --help` | All four invocations exited 0 with localized descriptions and empty stderr. |
| Manual controlling-PTY Ctrl-C | Synthetic unfinished input followed by byte 0x03 produced exit 130, restored terminal settings, and omitted the input from diagnostics. |
| `git diff --check` and final diff review | Passed; no protocol, storage, Operator-token policy, or private-network proposal changes. |

The PTY tests check hidden input on Enter, EOF with and without input,
English/Japanese prompts with redirected stdout, prompt-free JSON,
SIGINT cancellation, invalid UTF-8, and prompt-write failure. They verify
restored terminal/file flags, no echo, no input in diagnostics, and no
connection on cancellation/invalid input. The pipe test retains its writer
after the first line and observes completion without a prompt. Unit cases
cover LF, CRLF, EOF, empty input, retained whitespace, multiple lines, and
the 4096/4097-byte boundaries, including CRLF crossing the read cap.

The real disposable enrollment fixture checks labels on PTY stdout and
secret-free redirected stderr, including preservation of the origin's port.
It checks credential-directory mode 0700 and file mode 0600 and compares
saved files before and after rejection. Existing TLS rejection, pairing
expiry, reuse, scope, revocation and SQLite persistence tests passed in the
workspace run; inspected tests were not counted as passing separately.

Earlier attempts are retained here as failures, not successes:

- Implementation-stage compilation checks failed on the Tokio FD API and
  test type/lifetime errors. Those were corrected before successful runs.
- The first enrollment fixture assertion incorrectly assumed the protected
  directory contained only one file. The fixture now verifies every saved
  file's protection and unchanged contents after rejection.
- The first workspace check exited 1: the prompt-write failure fixture used
  a read-only stderr descriptor, which did not produce the intended error.
  Replacing it with a closed socket made the failure deterministic; the
  focused test and final workspace check passed.
- The first manual Ctrl-C probe exited 1 because macOS revoked the PTY when
  its session leader exited, preventing the parent's post-exit inspection.
  Keeping a wrapper session leader alive allowed verification of restored
  settings after the CLI exited; that probe passed.

Linux PTYs and PostgreSQL checks were not executed. Uncatchable process
termination cannot guarantee terminal restoration. Archive ordering against
`connect-workers-to-server` remains a workflow follow-up.

## Illustrative screens

All values below are fake; they are not usable credentials. Guidance and
prompts are on stderr. The input itself appears only in pairing stdout;
join does not echo pasted input.

English pairing stdout:

```text
Node ID: fixture-node
Pairing input:
fixture-pairing
```

English pairing stderr and the subsequent join prompt:

```text
Run on the Worker machine: azami worker join 'http://127.0.0.1:7420'
When prompted, paste only the pairing input.
Paste the pairing input and press Enter (input is hidden):
```

Japanese pairing stdout:

```text
Node ID: fixture-node
ペアリング入力:
fixture-pairing
```

Japanese pairing stderr and the subsequent join prompt:

```text
Worker の端末で実行してください: azami worker join 'http://127.0.0.1:7420'
入力を求められたら、ペアリング入力だけを貼り付けてください。
ペアリング入力を貼り付けて Enter を押してください（入力は表示されません）:
```

## Cancellation follow-up (member-5)

On macOS ARM64, added
`terminal_join_cancels_while_enrollment_response_is_pending` before changing
production code. A disposable loopback endpoint accepted request bytes and
withheld its response. The original code ignored SIGINT after terminal input
completed and returned deadline exit 7 instead of cancellation exit 130;
the focused test failed with exit 101. This was the required red test, not a
successful cancellation check.

The same signal receivers now remain alive through terminal input and the
entire enrollment future. Interrupted network waits return
`worker_enrollment_interrupted`, exit 130, retry_safe false, with no new
credential persistence. Guidance distinguishes checking an existing saved
credential from proving this attempt succeeded, and directs unresolved cases
to Operator revocation of the original pairing Node before fresh enrollment.
Input-phase cancellation retains its separate no-attempt classification.

The focused pending-response test passed after the fix (exit 0). The final
`cargo test -p azami --test worker_pairing` passed all 8 tests (exit 0),
including SIGINT/SIGTERM/SIGHUP/SIGQUIT after Enter, SIGTERM/SIGHUP/SIGQUIT
while input is hidden, and disappearance of the PTY master. Existing tests
also retain SIGINT input cancellation, EOF, invalid input, pipe behavior,
JSON, prompt failure and echo/restoration checks. The new typed classification
and English/Japanese message coverage passed in the workspace suite.

The terminal-disappearance fixture initially timed out because the child
inherited the PTY master. The helper now marks its descriptors close-on-exec.
A first attempt used the wrong rustix import module and failed compilation
(exit 101); this was corrected. On macOS the disconnected PTY can return EOF
with successful restoration rather than an I/O failure; the test therefore
accepts the existing empty-input rejection or typed input failure, and always
asserts no enrollment connection or credential write. It does not assert
restoration of a terminal that no longer exists. SIGKILL cannot be caught or
run the restoration guard; this is documented, not claimed as a passing
restoration test.

The first follow-up `mise run check` exited 1 with 581 passed, 1 failed and
29 skipped because it ran the earlier terminal-disappearance fixture. After
correcting that fixture, the final `mise run check` exited 0: 582 Nextest tests
passed and 29 were skipped; formatting, Clippy, boundaries, strict OpenSpec
(37 items) and doctests completed. Generated protocol doctests retain 24
ignores. `git diff --check` also exited 0.

Linux execution and PostgreSQL were not performed locally. All PTY cases
remain enabled under `cfg(unix)` without macOS-only exclusions or ignores.
The existing Ubuntu GitHub CI job in `.github/workflows/ci.yml` runs
`cargo xtask check --postgres`, including these executable tests; Linux
validation must be confirmed there before merging. No GitHub run was started
or claimed here, and no workflow change is needed. No live server, Worker,
Herdr, user configuration, commit or push was involved.

## Integrated candidate: accepted-socket fixture correction

The first integrated workspace check failed in
`terminal_join_cancels_while_enrollment_response_is_pending` at its first
accepted-stream read with `WouldBlock` (macOS OS code 35): 73 tests passed,
one failed and 32 were skipped; fail-fast left the rest unexecuted. The
listener was nonblocking and the accepted socket could retain that mode.

The fixture now explicitly sets only the accepted stream to blocking mode
before reading, retaining its existing five-second read timeout. Neither
production behavior nor deadlines changed; no retry-to-pass policy was added.

On macOS, the exact test was run 30 consecutive times using
`cargo test --locked -p azami --test worker_pairing terminal_join_cancels_while_enrollment_response_is_pending -- --exact`.
All 30 invocations exited 0 and each ran the requested test once. Every
invocation covered SIGINT, SIGTERM, SIGHUP and SIGQUIT. The loop would stop
on its first failure; none occurred.

The subsequent integrated `mise run check` exited 0: 615 Nextest tests passed
and 32 were skipped, with Clippy, generated bindings and documentation tests
also passing. Strict OpenSpec validation exited 0 (42 items), and
`git diff --check` exited 0. PostgreSQL and Linux execution were not performed;
no push, push dry-run, deployed service or user configuration was involved.
The three integration commits remain unchanged; this fixture correction is
a separate follow-up commit.
