#!/bin/sh
set -eu
here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
awk '
    /^\[dev-dependencies\]$/ {print; print "tracing-subscriber.workspace = true"; next}
    {print}
' apps/server/Cargo.toml > apps/server/Cargo.toml.trial
mv apps/server/Cargo.toml.trial apps/server/Cargo.toml
awk '
    /"ledger_api",/ {
        print
        print "        close_measurement = procedure == wire::FORMATION_SERVICE_END_RUN_SPEC.procedure,"
        next
    }
    {print}
' apps/server/src/lib.rs > apps/server/src/lib.rs.trial
mv apps/server/src/lib.rs.trial apps/server/src/lib.rs
fixture=apps/server/src/workers/team_directory_tests/direct_delivery.rs
awk '
    /ClosureHandoff::Receipt => \{/ {
        print
        print "                tokio::time::sleep(Duration::from_millis(35)).await;"
        next
    }
    {print}
' "$fixture" > "$fixture.trial"
mv "$fixture.trial" "$fixture"
cat "$here/team-close-receipt-signal-fixture.rs" >> "$fixture"
