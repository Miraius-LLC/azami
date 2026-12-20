# Design

Measure Bind and Begin with a monotonic clock at their existing call
sites. Capture the remaining acknowledged permit before formatting any
input. Keep the diagnostic in the native offer handler, with the adapter
identifying its last pre-input stage. Use Unix milliseconds for the
attempt start and the diagnostic timestamp so operators can compare the
attempt window with the Server's slow-writer records. A missing timing
is null. An acknowledged permit with no time left is zero.

Use the existing diagnostic sink. Do not infer a deadline from an
unclassified RPC failure or from a missing reply after input may have
reached the provider. No stage adds a wait or changes an input check.
