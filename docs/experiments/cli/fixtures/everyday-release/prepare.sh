#!/bin/sh
set -eu
fixture=docs/experiments/cli/fixtures/command-latency-baseline
root=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
# This function from the baseline is a deterministic 11,800-event fixture.
sh "$fixture/instrument-census-seed.sh"
smoke=apps/azami/tests/cli_smoke.rs
awk -v overlay="$root/everyday.rs" '
  /let root = std::path::Path::new\(env!\("CARGO_TARGET_TMPDIR"\)\)/ {
    sub(/std::path::Path::new\(env!\("CARGO_TARGET_TMPDIR"\)\)/, "std::path::PathBuf::from(std::env::var_os(\"AZAMI_EVERYDAY_ROOT\").unwrap_or_else(|| env!(\"CARGO_TARGET_TMPDIR\").into()))")
    roots++
  }
  /^    async fn run_member_report_contract\(/ { benchmark = 1 }
  benchmark && /^                let mut command = fixture.directory.azami\(\);$/ && !override {
    print "                let mut command = std::env::var_os(\"AZAMI_LATENCY_CLI\").map_or_else(|| fixture.directory.azami(), |path| fixture.directory.azami_at(std::path::Path::new(&path)));"
    print "                if std::env::var_os(\"AZAMI_EVERYDAY_PHASES\").is_some() { command.env(\"AZAMI_WAIT_PHASE_PROBE\", \"1\"); }"
    override++
    next
  }
  { print }
  /^        let run = "run:member-cli";$/ {
    while ((getline line < overlay) > 0) print line
    close(overlay)
    injected++
  }
  END { if (injected != 1 || override != 1 || roots == 0) exit 1 }
' "$smoke" > "$smoke.bench"
mv "$smoke.bench" "$smoke"
{
    printf '\nmod delay_trace {\n'
    cat "$fixture/delay-trace.rs"
    printf '}\n'
} >> "$smoke"
