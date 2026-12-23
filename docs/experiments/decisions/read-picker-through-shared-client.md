+++
date = "2026-12-08"
area = "Clients"
title = "Read Formation picker drafts through the shared client"
status = "Adopted"
experiment = "Open a seating draft from the server picker projection and exercise new and active Runs with fixture responses at the picker boundary."
result = "Fixtures cover Role order, pane identity within a Node, replacement sessions, and binding freshness. Native latency: not measured."
reason = "A single read path keeps the draft tied to the authenticated server view and its revisions."
+++

At `f8e3e714b`, `cargo test --locked -p azami-cli --lib --test formation_picker`
exercised the original projection and draft. That picker used the Formation
definition for the Role order of a new Run and the server's seating view
for an active Run. A pane could carry a binding revision only while its
session observation was current.

Once the server exposes the read and Herdr opens the picker, measure
action invocation to the first usable frame and server observation to
rendered activity. Record the Herdr version, fixture, load, sample count,
and p50, p95, and p99.
