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
the original fixture checks. The current Herdr Picker's creation tests
in [popup.rs](../../../plugins/herdr/src/picker/popup.rs) exercise the active
key handling and backend boundary. They cover draft retention, a fresh review
after a refused confirmation, and lookup of the original creation after an
uncertain response. The backend fixture records submissions and lookups.

Measure native action to first usable frame, key input to rendered
selection, and Herdr event to rendered activity after the popup and
server client are wired. Use the same pane and Role fixtures across
samples. Record the host version, load, sample count, and p50, p95, and
p99 before drawing conclusions about latency.
