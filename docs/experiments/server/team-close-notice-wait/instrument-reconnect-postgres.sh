#!/bin/sh
set -eu
here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
fixture=apps/server/src/workers/team_directory_tests.rs
delivery=apps/server/src/workers/direct_delivery.rs
awk '
    /\.with_window_task_notice_renderer\(renderer\),/ {
        print "            .with_window_task_notice_renderer(renderer)"
        print "            .with_formation_notice_renderer(Some(|_, _| Some(\"Advance\".into()))),"
        count++
        next
    }
    {print}
    END {if(count!=1)exit 1}
' "$fixture" > "$fixture.trial"
mv "$fixture.trial" "$fixture"
awk '
    /pub\(crate\) async fn announce_closure\(/ {closure=1}
    closure && /let _ = tokio::time::timeout_at\(/ {
        print "        #[cfg(test)]"
        print "        if command.starts_with(\"close-reconnecting-\") { CLOSE_TRIAL_ADMITTED.notify_one(); }"
        closure=0
        count++
    }
    {print}
    END {if(count!=1)exit 1}
' "$delivery" > "$delivery.trial"
printf '\n#[cfg(test)]\npub(super) static CLOSE_TRIAL_ADMITTED: tokio::sync::Notify = tokio::sync::Notify::const_new();\n' >> "$delivery.trial"
mv "$delivery.trial" "$delivery"
cat "$here/reconnect-postgres-fixture.rs" >> apps/server/src/workers/team_directory_tests/direct_delivery.rs
