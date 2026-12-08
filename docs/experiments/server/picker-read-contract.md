# Picker observation and seating read

The shared client reads pane observations and, when a Run is selected, the
Run's seating and Role order in one read. The server qualifies panes by
Node and distinguishes current observations from stale ones. An opaque
pane-to-session binding revision is separate from the Run's opaque
seating-plan revision. The Run lifecycle owns how seating commands check
the affected Members' Assignment sets.

The client uses the existing authenticated Connect transport, deadline,
and read-only retry policy. Peers advertise `formation.picker-view` to
enable this read. A peer that omits the capability still supports the
client's existing operations.

## Verification

```sh
cargo test --locked -p azami-client picker
cargo test --locked -p azami-protocol
```

The client tests run against a local Connect fixture with a sample Run,
two Node-qualified panes, and distinct revisions. A fixture that omits
the capability establishes whether the client can reject the request
before dispatch. The fixture also checks a read without a selected Run
and rejects seating for the wrong Run.

Before implementation, the client tests failed to compile because the
read types and method were absent. The initial run after regeneration passed 15 client
tests and eight protocol tests, including the generated binding check.

These checks cover the wire and client boundary. Live service registration,
Worker publication, and the Run seating read model remain implementation
work. End-to-end latency remains unmeasured until a live server can return
this view.
