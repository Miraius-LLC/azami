Superseded by [committing Team closure with its notices](../2026-12-24-commit-team-close-with-notices/proposal.md). Team close returns after commit and delivery can finish separately.

## Why

Team close polls the Ledger every 100 ms after dispatching advance notices. A recorded handoff can wait for the next poll, and an unconfirmed recipient incurs repeated database work during the five-second window.

## What Changes

- Wake the existing close wait when a matching receipt is recorded.
- Read the Ledger before accepting a confirmation and keep one bounded reconciliation read near the deadline.
- Preserve the existing eligibility check, deadline, and unconfirmed Roles.
