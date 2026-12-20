The shared Task read preparation already inspects Team histories under the
same transaction as Worker and seat verification. Keep normal Team
selection and use that snapshot to distinguish a missing full ID when a
single verified coordinator context applies. Named Team selection still
prefers its existing eligible matches. Short references and unverified
contexts keep their existing diagnostics.

Use the existing wire and CLI error codes. Supply an unscoped Task history
command when the uncertain create has no known Team. Extend the existing
localized message and CLI guidance for the reconciliation-only form.
