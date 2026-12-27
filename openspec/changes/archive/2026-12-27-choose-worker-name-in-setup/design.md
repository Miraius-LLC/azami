## Prompt and result

On macOS and Linux, ask after the setup review returns and restores the terminal, using the chosen language and before saving preferences or applying selected steps. Keep the existing cancellation and closed-input behavior during review. At the name prompt, Enter or end of input accepts the displayed candidate. An invalid typed value reports the existing name constraint and stops setup. Use the same candidate before step application in `--yes` mode. Windows already requires `--yes`; keep that entry path. Its existing configuration-file procedure remains available for a custom name.

Read the OS name locally, without DNS or a network request. Strip a final `.local`, then use the same display-name validator as Worker startup. Treat an empty or invalid result as unavailable. Keep an explicitly empty setting distinct from a missing key.

## File and activation

Before enrollment, resolve `worker.toml` beside user settings under the current HOME/XDG context. For an owned service, resolve the saved `--config` first, or the implicit file using its saved context. If setup cannot verify the Worker’s configuration, report where to check the existing deployment instead of writing a different file. A subsequent manual Worker launch or `node add --config` uses the file specified there.

Read the file immediately before editing the single key, including when the file or section is absent. Reuse comment-preserving TOML editing and the existing atomic writer. Preserve other keys, comments, and file permissions. A malformed file or failed write leaves the original intact and is reported by setup.

Publish through the existing Worker startup and handshake. Save before the Worker service step so a first start sees the new name. An unenrolled machine keeps the existing `node add` guidance. For a saved change that requires applying to an existing managed Worker, offer `azami worker restart`. For a foreground Worker, show how to restart with the same invocation and configuration. Naming does not enroll, replace credentials, or initiate a restart.
