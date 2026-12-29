## Context

The managed host owns the receipt listener and queue; the child owns a
connection generation and delivery admission. Installation convergence retains
its existing authority for a committed replacement.

## Decisions

- Keep the one-attempt budget in the running host. Consume it before launching
  a replacement so startup failure also exhausts it. Channel closure alone
  cannot authorize launch: wait for the OS exit status and reap the process.
- Verify the selected image against the exited child's verified fingerprint and
  reuse the managed start, prepare, Ready, and Open path. Preserve the expected
  Node and origin and respect any operator action already in progress.
- Detach the exited generation through the existing receipt path. Leave the
  saved queue in the host for the successor and use the existing server
  admission rules for any eligible reoffer. Exit is not proof of non-submission.
- Report exhausted or failed recovery through the existing admission status and
  logs. An explicit service restart creates a new host and a new budget.

## Risks / Trade-offs

A persistent failure still requires operator intervention. Limiting recovery to
one attempt avoids a crash loop while covering an isolated child failure.

As at normal startup, wait for Ready through a Server outage and keep the existing
registration checks in order. The existing 12-second Hello wait fits the 30-second stop budget.
