#!/bin/sh
# Run from this fixture directory. Output contains only timings and fixed labels.
set -eu
old=evidence/summary.tsv
new=evidence/follow-up-4e47
tmp=$(mktemp -d)
trap 'rm -f "$tmp/sql-execution.tsv" "$tmp/current.tsv"; rmdir "$tmp"' EXIT
{
    printf 'case\tindex\texit\tns\tcode\n'
    awk -F '\t' '$2 ~ /^[0-9]+$/ && $3 ~ /^(before|after)$/ {
        printf "sql-%s-%s\t%d\t0\t%.0f\t-\n", $1, $3, $2 - 1, $5 * 1000000
    }' "$new/sql.tsv"
} > "$tmp/sql-execution.tsv"
bun summarize.ts 4e47e7368 "$new/live.tsv" "$new/local.tsv" "$new/service.tsv" \
    "$new/unseated.tsv" "$new/plain.tsv" "$new/picker.tsv" "$new/picker-unseated.tsv" \
    "$new/team.tsv" "$new/admin.tsv" "$new/admin-live.tsv" "$new/request.tsv" \
    "$tmp/sql-execution.tsv" > "$tmp/current.tsv"
awk -F '\t' '
BEGIN { OFS = FS }
FILENAME == ARGV[1] {
    if (FNR > 1 && $11 != "reference") {
        key = $2 FS $3
        p50[key] = $6
        p95[key] = $7
        baseline[key] = $12
    }
    next
}
FILENAME == ARGV[2] {
    if ($1 == "sql-execution.tsv" && $2 ~ /-before$/) {
        sub(/-before$/, "-after", $2)
        key = $2 FS $3
        p50[key] = $6
        p95[key] = $7
        baseline[key] = "8c113feb-equivalent-sql"
    }
    next
}
FNR == 1 { print $0, "server_flavor", "baseline_revision", "baseline_p50_ms", "baseline_p95_ms"; next }
{
    flavor = "none"
    if ($1 ~ /^(live|unseated|plain|picker|picker-unseated)\.tsv$/) flavor = "deployed-pg19"
    if ($1 == "service.tsv" || $2 == "node-show-service") flavor = "local-macos-service"
    if ($1 == "admin-live.tsv") flavor = "local-admin-endpoint-unavailable"
    if ($1 ~ /^(team|admin|request|sql-execution)\.tsv$/) flavor = "isolated-pg19"
    if ($1 == "sql-execution.tsv") {
        $11 = $2 ~ /-before$/ ? "historical-sql" : "component"
        if ($2 ~ /-before$/) $12 = "8c113feb-equivalent-sql"
    }
    key = $2 FS $3
    print $0, flavor, (key in baseline ? baseline[key] : "-"),
        (key in p50 ? p50[key] : "-"), (key in p95 ? p95[key] : "-")
}' "$old" "$tmp/current.tsv" - < "$tmp/current.tsv"
