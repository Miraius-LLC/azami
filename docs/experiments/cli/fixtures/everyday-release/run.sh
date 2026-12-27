#!/bin/sh
set -eu
umask 077
if [ "$#" -ne 4 ]; then
    printf 'Usage: sh run.sh CLI CLI_SMOKE_TEST OUTPUT ROUNDS\n' >&2
    exit 2
fi
cli=$1 test=$2 output=$3 rounds=$4
expected=61fe01a237c790c14a9938121acbb2b7bb3750b3
version=$("$cli" --version)
case "$version" in
    *"(commit $expected; source clean)") ;;
    *) printf 'Expected the clean release CLI at %s.\n' "$expected" >&2; exit 2 ;;
esac
mkdir "$output"
output=$(CDPATH='' cd -- "$output" && pwd)
mkdir "$output/fixture-home"
printf '%s\n' "$version" > "$output/version.txt"
shasum -a 256 "$cli" "$test" | awk '{print $1}' > "$output/binary.sha256"
{
    uname -mrs
    uptime
    /usr/sbin/sysctl -n machdep.cpu.brand_string hw.logicalcpu
    ps -axo comm | awk -F/ '$NF ~ /^(cargo|rustc|rust-lld|clang|clang\+\+)$/ { count[$NF]++ } END { for (kind in count) print kind, count[kind] }'
} > "$output/begin.txt"
status=0
if command -v gtimeout >/dev/null 2>&1; then
    timeout_tool=gtimeout
else
    timeout_tool=timeout
fi
/usr/bin/time -p "$timeout_tool" -k 3 65 env AZAMI_EVERYDAY_ROOT="$output/fixture-home" AZAMI_LATENCY_CLI="$cli" AZAMI_EVERYDAY_ROUNDS="$rounds" "$test"     worker_connection::coordinator_assigns_and_assignee_reads_and_reports_from_verified_panes     --exact --nocapture > "$output/fixture.private" 2>&1 || status=$?
uptime > "$output/end.txt"
{
    printf 'case\tindex\texit\tns\n'
    awk -F '\t' 'NF==4 && $1 ~ /^[a-z0-9-]+$/ && $2 ~ /^[0-9]+$/ && $3 ~ /^-?[0-9]+$/ && $4 ~ /^[0-9]+$/' "$output/fixture.private"
} > "$output/samples.tsv"
{ awk '/^EVERYDAY(_HISTORY|_WALL_MS| )|^CASE_FAILURE |^real |^test result:/' "$output/fixture.private"; } > "$output/status.txt"
exit "$status"
