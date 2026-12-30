## Decision

Keep the last verified local registration or native window when a fresh
check is unavailable. An unchecked window still needs fresh evidence before
it can accept input. A confirmed change can retire the old evidence.

Use the existing service, Worker, Member, and Picker entry points to
distinguish unavailable checks from confirmed changes. Report enrollment
administrator lock contention separately from directory permission errors.
This uses the existing observation and verification paths and requires no
new persisted state or protocol fields.
