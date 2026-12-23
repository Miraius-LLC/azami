#!/bin/sh
set -eu
case "${1:-}" in
    cli)
        file=apps/azami/src/worker_service.rs
        awk '
            /    let \(manifest, job\) = if let Some\(update\) = &update/ {
                phase=1
                print "    crate::wait_probe_mark(\"registration_begin\");"
            }
            phase && /    let provider_availability = match/ {
                print "    crate::wait_probe_mark(\"registration_end\");"
                print "    crate::wait_probe_mark(\"provider_begin\");"
            }
            phase && /^    let linger = if paths.platform/ {
                print "    crate::wait_probe_mark(\"provider_end\");"
                print "    crate::wait_probe_mark(\"service_manager_begin\");"
            }
            phase && /^    let plan = manifest.as_ref\(\).map\(Manifest::worker_plan\);/ {
                print "    crate::wait_probe_mark(\"service_manager_end\");"
                print "    crate::wait_probe_mark(\"codex_begin\");"
            }
            phase && /^    let codex_delivery = if manifest.is_none\(\)/ {
                print "    crate::wait_probe_mark(\"codex_end\");"
            }
            phase && /^    let managed = if let Some\(manifest\) = &manifest/ {
                print "    crate::wait_probe_mark(\"managed_child_begin\");"
            }
            phase && /^    let adapter_settings = manifest.as_ref\(\).map/ {
                print "    crate::wait_probe_mark(\"managed_child_end\");"
                phase=0
                done++
            }
            {print}
            END {if(done!=1) exit 1}
        ' "$file" > "$file.delay"
        mv "$file.delay" "$file"
        file=apps/azami/src/main.rs
        awk '
            /^fn main\(\) -> ExitCode \{$/ {
                print "struct WaitExecuteProbe;"
                print "impl Drop for WaitExecuteProbe {"
                print "    fn drop(&mut self) { wait_probe_mark(\"wait_rpc_end\"); }"
                print "}"
            }
            /let response = reader.reader.execute\(request.clone\(\), deadline\).await;/ {
                print "                wait_probe_mark(\"wait_rpc_begin\");"
                print "                let _wait_execute = WaitExecuteProbe;"
                done++
            }
            {print}
            END {if(done!=1) exit 1}
        ' "$file" > "$file.delay"
        mv "$file.delay" "$file"
        ;;
    server)
        file=apps/server/src/workers/direct_delivery.rs
        awk '
            /pub\(crate\) async fn announce_closure\(/ {closure=1}
            closure && /let notice = format!\("team-close:advance:/ {
                print "        let delay_epoch = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();"
                print "        let delay_start = delay_epoch();"
            }
            closure && /        self.wait_for_closure_notices\(&notice, recipients, deadline\)/ {
                print "        let delay_push_end = delay_epoch();"
                print "        let result = self.wait_for_closure_notices(&notice, recipients, deadline).await;"
                getline
                print "        if std::env::var_os(\"AZAMI_DELAY_PROFILE\").is_some() {"
                print "            eprintln!(\"DELAY_WAIT {} {} {}\", delay_start, delay_push_end, delay_epoch());"
                print "        }"
                print "        result"
                closure=0; done++
                next
            }
            {print}
            END {if(done!=1) exit 1}
        ' "$file" > "$file.delay"
        mv "$file.delay" "$file"
        ;;
    *) exit 2 ;;
esac
