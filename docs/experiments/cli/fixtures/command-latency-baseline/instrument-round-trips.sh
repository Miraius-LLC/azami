#!/bin/sh
set -eu
fixture=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
case "${1:-}" in
    cli)
        file=packages/client/src/lib.rs
        awk '
            /        let pending_response = self.http.request\(request\);/ {
                print "        let mut request = request;"
                print "        if std::env::var_os(\"AZAMI_ROUND_TRIP_PROFILE\").is_some() {"
                print "            request.headers_mut().insert(\"x-azami-round-trip-fixture\", http::HeaderValue::from_static(\"1\"));"
                print "        }"
                count++
            }
            {print}
            END {if(count!=1)exit 1}
        ' "$file" > "$file.trip"
        mv "$file.trip" "$file"
        ;;
    local-status)
        file=apps/azami/src/worker_service.rs
        awk '
            /let mut child = Command::new\("\/bin\/launchctl"\)/ {
                print "        crate::wait_probe_mark(\"launchctl_call\");"
                count++
            }
            {print}
            END {if(count!=1)exit 1}
        ' "$file" > "$file.trip"
        mv "$file.trip" "$file"
        file=apps/azami/src/managed_worker.rs
        awk '
            /^pub\(crate\) async fn status\(receipt:/ {status=1}
            status && /let mut stream = UnixStream::connect\(installer_socket\(receipt\)\)/ {
                print "        crate::wait_probe_mark(\"managed_status_call\");"
                status=0
                count++
            }
            {print}
            END {if(count!=1)exit 1}
        ' "$file" > "$file.trip"
        mv "$file.trip" "$file"
        file=apps/worker/src/delivery.rs
        awk '
            /async fn resolve_codex_executable\(/ {resolve=1}
            resolve && /let mut command = Command::new\(&executable\)/ {
                print "        if std::env::var_os(\"AZAMI_WAIT_PHASE_PROBE\").is_some() {"
                print "            eprintln!(\"ROUND_LOCAL codex_queue_help\");"
                print "        }"
                resolve=0
                count++
            }
            {print}
            END {if(count!=1)exit 1}
        ' "$file" > "$file.trip"
        mv "$file.trip" "$file"
        ;;
    server)
        file=apps/server/src/lib.rs
        awk '
            /        "ledger_api",/ {
                print
                print "        round_trip_fixture = request.headers().get(\"x-azami-round-trip-fixture\").is_some(),"
                count++
                next
            }
            {print}
            END {if(count!=1)exit 1}
        ' "$file" > "$file.trip"
        mv "$file.trip" "$file"
        file=apps/azami/tests/cli_smoke.rs
        awk -v layer="$fixture/round-trip-layer.rs" -v scenario="$fixture/round-trip-scenario.rs" '
            /    async fn member_report_contract\(/ {
                while ((getline line < layer) > 0) print line
                close(layer)
                function_started=1
            }
            function_started && /        let _ = tracing_subscriber::fmt\(\)/ && !installed {
                print "        use tracing_subscriber::prelude::*;"
                print "        let round_trip_sql = RoundTripSql::default();"
                print "        let _round_trip_scope = std::env::var_os(\"AZAMI_ROUND_TRIP_PROFILE\").map(|_| {"
                print "            tracing::subscriber::set_default(tracing_subscriber::registry().with(round_trip_sql.clone()))"
                print "        });"
                installed++
            }
            {print}
            /^        let run = "run:member-cli";$/ {
                while ((getline line < scenario) > 0) print line
                close(scenario)
                inserted++
            }
            END {if(installed!=1 || inserted!=1)exit 1}
        ' "$file" > "$file.trip"
        mv "$file.trip" "$file"
        ;;
    *) exit 2 ;;
esac
