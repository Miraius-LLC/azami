# Claude 2.1.348 submission-origin probe

Use the disposable macOS setup from the
[background lineage trial](../../../docs/research/claude-seat-lineage.md).
Keep A running, start B with `claude --bg --fork-session --resume OLD.jsonl`,
and verify B's registered messaging socket and kernel peer. Use a
private home, private PTYs, loopback model stub and no Herdr. Record the
full UserPromptSubmit JSON in a private hook log.

1. Send a plain prompt with no Azami frame to B's registered native
   socket. Wait for the prompt hook and the completed turn.
2. Use the job ID returned by the background command with `claude attach`
   in a separate fixture PTY. Submit exactly the same text using the
   attach terminal's composer and wait for its completed turn. This PTY
   input simulated the person's submit. Task and Message control
   deliveries still used only the native socket.
3. Compare keys and values in the two hook payloads. Re-read the
   registration to check that B's PID, session and socket stayed the same.

The two submissions both reached UserPromptSubmit on the same B.
Both payloads contained `cwd`, `hook_event_name`, `permission_mode`,
`prompt`, `prompt_id`, `session_id` and `transcript_path`.
Only `prompt_id` differed. Both values had the same UUID shape.
This single comparison found no source field that could distinguish
interactive input from native input. The native Task and Message
controls each produced one correlated report at the scratch Receipt
listener. Using the full session UUID instead of the background job
ID did not confirm attachment in two initial attempts. Neither
attempt supplied the interactive half of the comparison.

In the reported case, the person's input in B would qualify once a
provider links the interactive ingress to B's accepted prompt ID.
The current hook alone cannot establish that fact, even if B's
lineage, process, user and socket are verified. The probe did not
exercise a product seat move, a provider with positive human-ingress
evidence or the Worker and Ledger acceptance tests.
