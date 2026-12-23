+++
date = "2026-12-08"
area = "Plugins"
title = "Exercise the Formation picker with a fixture client"
status = "Adopted"
experiment = "Drive the CLI picker with an in-memory view and record confirmed drafts at the client boundary."
result = "Fixture checks cover Role order, draft retention, cancellation, confirmation, and display in both locales. Native latency: not measured."
reason = "The same draft interaction can be exercised before the Run and observation APIs are connected."
+++

At `924633d33`, `cargo test --locked -p azami-cli --test formation_picker` ran
the original fixture checks. The current Herdr picker has its own fixture
checks in `plugins/herdr/src/picker/tests.rs`. A confirmed draft crosses the client boundary once.
The fixture covers keyboard inputs at the draft boundary, including a
repeated confirmation after a lost response. The eventual adapter owns
the mapping from a draft to the server's Run commands and revisions.

Measure native action to first usable frame, key input to rendered
selection, and Herdr event to rendered activity after the popup and
server client are wired. Use the same pane and Role fixtures across
samples. Record the host version, load, sample count, and p50, p95, and
p99 before drawing conclusions about latency.
