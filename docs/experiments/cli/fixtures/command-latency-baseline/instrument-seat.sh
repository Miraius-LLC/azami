#!/bin/sh
set -eu

# Apply to a disposable source tree before compiling the diagnostic CLI.
span() {
    file=$1
    shift
    awk -v functions="$*" '
        BEGIN { count = split(functions, names, " ") }
        {
            for (i = 1; i <= count; i++) {
                if ($0 ~ ("^[[:space:]]*(pub[^ ]* )?(async )?fn " names[i] "\\(")) {
                    label = names[i]
                    matches++
                    break
                }
            }
            print
            if (label != "" && /\{$/) {
                print "    let _seat_phase = SeatPhase::start(\"" label "\");"
                label = ""
            }
        }
        END { if (matches != count || label != "") exit 1 }
    ' "$file" > "$file.seat"
    cat >> "$file.seat" <<'RUST'

struct SeatPhase(&'static str, Option<std::time::Instant>);

impl SeatPhase {
    fn start(label: &'static str) -> Self {
        Self(
            label,
            std::env::var_os("AZAMI_SEAT_PHASE_PROBE").map(|_| std::time::Instant::now()),
        )
    }
}

impl Drop for SeatPhase {
    fn drop(&mut self) {
        if let Some(start) = self.1 {
            eprintln!("SEAT_PHASE\t{}\t{}", self.0, start.elapsed().as_nanos());
        }
    }
}
RUST
    mv "$file.seat" "$file"
}

span apps/azami/src/main.rs capture observe_member_connection
span apps/azami/src/owned_mcp.rs native_caller
span apps/worker/src/claude/mod.rs native_codex_caller_target native_codex_caller_session local_member_session
span apps/worker/src/claude/native_codex.rs caller
span apps/worker/src/claude/qualified/mod.rs resolve_claude
span apps/worker/src/claude/qualified/observation.rs resolve_claude_pane
span plugins/herdr/src/observation.rs session_at subscribe_lifecycle read_stable_snapshot snapshot resolve_claude_pane     reconcile_window_session foreground_processes

file=plugins/herdr/src/observation.rs
awk '
    /let mut bytes = serde_json::to_vec\(&json!\(\{"id": id, "method": method,/ {
        print "        if std::env::var_os(\"AZAMI_SEAT_PHASE_PROBE\").is_some() {"
        print "            match method {"
        print "                \"events.subscribe\" | \"session.snapshot\" | \"pane.process_info\" | \"pane.get\" => eprintln!(\"SEAT_PHASE\\t{method}\\t0\"),"
        print "                _ => eprintln!(\"SEAT_PHASE\\tother_herdr_request\\t0\"),"
        print "            }"
        print "        }"
    }
    { print }
' "$file" > "$file.seat"
mv "$file.seat" "$file"
