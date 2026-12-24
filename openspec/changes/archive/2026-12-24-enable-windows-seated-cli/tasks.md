## Implementation

- [x] Reuse the verified binding and shared dispatch on Windows.
- [x] Exercise report submission, Task closure, Team closure, and refusal
  from outside the verified conversation on Windows.

Run the focused test in an isolated Windows logon. It uses a real Worker,
a loopback Server, and fixture processes for the terminal and provider.

```powershell
cargo nextest run --locked -p azami --bin azami --run-ignored all -E 'test(=windows_formation_cli::verified_windows_caller_writes_and_closes_a_task_and_team)'
```
