+++
date = "2026-12-12"
area = "Storage"
title = "Require an explicit Ledger generation upgrade"
status = "On hold"
experiment = "For v0.0.3, evaluate an explicit Ledger generation transition before enabling event writes that a previous Server cannot read."
result = "Unverified. v0.0.2 relies on the operator stopping v0.0.1 and taking a backup before upgrading."
reason = "Keep the v0.0.2 upgrade instructions actionable while the explicit transition and rollback contract are evaluated."
+++

Evaluate how a generation transition would record the operator's intent,
handle existing reader registrations, and prevent incompatible writes
before the transition. Exercise an upgrade from existing v0.0.1 SQLite
data and cover reader and writer compatibility on both supported databases.
See [the current upgrade instructions](../../operations/server.md#upgrade-from-v001-to-v002).

An early deployment proposal would have let an older Server accept
unknown newer applied migration IDs if they were compatible. The
proposal did not give that binary a way to classify an unknown ID as
safe. The proposed check could not distinguish a harmless addition from
a ledger change affecting replay. Carry forward the requirements to
identify the generation explicitly and test mixed-reader and rollback
behavior. See [storage compatibility](../../adr/0005-storage-and-speed.md#migrations-and-version-compatibility).
