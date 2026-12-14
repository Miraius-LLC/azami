# Run status JSON baseline

`run-status-legacy.json` records output from the pre-overview renderer inherited
by this worktree (the implementation base is 06c2946 plus the design merge).
During implementation the existing renderer was first extracted without changing
its fields, then executed against the seven response constructors retained in
`legacy_status_compatibility::preserves_pre_change_json_fields`. The temporary
capture test was removed before adding overview rendering. These expected values
must not be regenerated from the new renderer.

The comparison removes only `result.member_overview`. It compares the remaining
whole envelope structurally, including null fields, empty arrays and legacy
Task IDs. Separate server tests establish authorization; these fixed response
fixtures check rendering compatibility, not production measurements.

The two populated cases were added during review by transcribing the existing
`ReceiptOutput` and `DeliveryNoticeOutput` contracts at base commit `06c2946`,
not by capturing the new renderer. They freeze nonzero deferral/abandonment
counts, reason codes, repair commands, non-submission details, abandonment text,
and distinct source/occurrence seconds and nanoseconds. The ended case also
requires `after_run_end: true`. The original seven captured cases remain intact.

After merging delivery recovery from develop, the compatibility test separately
asserts its five additive fields and the later cancellation-notice field before removing them for the frozen baseline
comparison. No baseline fields are removed or rewritten.
