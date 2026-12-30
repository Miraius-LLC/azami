## Why

Temporary failures to read registrations, window identities, or current Member observations can be reported as removal, a changed session, or revoked authority. An instance lock conflict can also be reported as unsafe permissions.

## What Changes

- Preserve the saved terminal adapter when its registration cannot be verified.
- Retain evidence of an unchanged native window while checking its conversation again.
- Distinguish temporary observation failures from confirmed Member identity mismatches.
- Distinguish an enrollment administrator lock conflict from unsafe directory permissions and an unchecked Picker session from a changed session.

## Capabilities

### Modified Capabilities

- `service-autostart`
- `direct-delivery`
- `member-identity`
- `cli-failures`

## Impact

The changes are local to existing service, Worker, Member, and Picker entry points. No persistent fields or protocol changes are needed.
