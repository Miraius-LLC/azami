## 1. Delivery

- [x] 1.1 Resolve a dedicated endpoint from Herdr foreground evidence and verify the socket peer before input.
- [x] 1.2 Use the endpoint for existing Message steering and reconcile possible input on the same verified route.
- [x] 1.3 Verify mixed launches, listener loss, wrong thread, and active Message delivery.

## 2. Launcher investigation

- [x] 2.1 Verify forced exit in an isolated launcher, and record the ownership and cleanup design.

The isolated launcher SIGKILL record has SHA-256
`ad442d67e82eba3ff39bb29022fda76699b63e4bf82267314566e67fdd2e9e4c`.
The live Herdr foreground client and App Server had the same guardian,
and both processes and the socket disappeared after launcher death.
That separate-watcher prototype preceded the opt-in command below.

## 3. Opt-in launch and live acceptance

- [x] 3.1 Launch the App Server and TUI together from `azami agent create codex`.
- [x] 3.2 Verify normal exit, parent loss, guardian loss, and interruption during startup.
- [x] 3.3 Send Messages through the Server and Worker to real Codex in idle, busy, and interrupted cases.
- [x] 3.4 Record the launcher process count, footprint, and default-launch integration plan.

See the [launch and delivery record](../../../../docs/experiments/worker/codex-window-launch.md)
for the real macOS results and the retained footprints.

- [x] Verify a pending Task reaches a fresh dedicated window once without typing in the recipient pane. The isolated macOS fixture used Herdr 0.9.5, Codex 0.179.0 and a local model endpoint.
- [x] Verify the Rust fixture records exactly one first Task turn and one
  start Receipt. Verify that a different peer or process generation, an
  unreadable probe, or a second selectable conversation prevents input.
