#!/bin/sh
set -eu

fixture=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
historical="$fixture/../../../storage/fixtures/idle-history/storage.rs"
ledger=packages/storage/src/ledger.rs
# Copy the historical deterministic seed, excluding its CPU sampler.
awk '
    /^impl Storage \{/ {seed=1}
    seed && /let dest = SeatBinding \{/ {
        print "            let dest = if index == 0 {"
        print "                initial.seat_binding(member).ok_or(LedgerError::InvalidEvent)?.clone()"
        print "            } else {"
        print "                SeatBinding { node_id: node.clone(), pane_id, session_id, window_id: None }"
        print "            };"
        next
    }
    seed && /self.begin_ledger_write\(\)/ {
        sub(/self.begin_ledger_write\(\)/, "self.begin_ledger_write_with(\"historical_census_seed\", |_, _| LedgerError::Write)")
    }
    seed {print}
' "$historical" >> "$ledger"

smoke=apps/azami/tests/cli_smoke.rs
awk -v overlay="$fixture/census-members.rs" '
    {print}
    /^        let run = "run:member-cli";$/ {
        while ((getline line < overlay) > 0) print line
        close(overlay)
        count++
    }
    END {if (count!=1) exit 1}
' "$smoke" > "$smoke.census"
mv "$smoke.census" "$smoke"
