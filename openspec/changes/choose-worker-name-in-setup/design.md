## Prompt and result

On macOS and Linux, ask after the setup review returns and restores the terminal, using the chosen language and before saving preferences or applying selected steps. Keep the existing cancellation and closed-input behavior. An invalid typed value gets the existing name constraint and a chance to correct it. Use the same name decision before step application in `--yes` mode. Windows already requires `--yes`; keep that entry path. Its existing configuration-file procedure remains available for a custom name.

Read the OS name locally, without DNS or a network request. Strip a final `.local`, then use the same display-name validator as Worker startup. Treat an empty or invalid result as unavailable. Keep an explicitly empty setting distinct from a missing key.

## File and activation

Before enrollment, resolve `worker.toml` beside user settings under the current HOME/XDG context. For an owned service, resolve the saved `--config` first, or the implicit file using its saved context. If setup cannot verify the Worker’s configuration, report where to check the existing deployment instead of writing a different file. A subsequent manual Worker launch or `node add --config` uses the file specified there.

Reuse the existing comment-preserving TOML edit and checked atomic publish used for Worker adapter settings. Edit the single key, including when the file or section is absent. Preserve other keys, comments, and file permissions. A conflicting edit or invalid file leaves the original intact and is reported through the existing setup result.

Publish through the existing Worker startup and handshake. Save before the Worker service step so a first start sees the new name. An unenrolled machine keeps the existing `node add` guidance. For a saved change that requires applying to an existing managed Worker, offer `azami worker restart`. For a foreground Worker, show how to restart with the same invocation and configuration. Naming does not enroll, replace credentials, or initiate a restart.
