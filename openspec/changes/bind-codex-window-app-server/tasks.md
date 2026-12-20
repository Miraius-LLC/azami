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
The launcher itself remains a design for the next change.
