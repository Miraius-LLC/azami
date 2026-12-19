#!/bin/sh
set -eu
umask 077
: "${WAIT_TEST:?Set this to the instrumented cli_smoke test executable}"
: "${AZAMI_BIN:?Set this to the matching azami executable}"
: "${EVIDENCE:?Set this to a new evidence directory}"
mkdir "$EVIDENCE"
journal="$EVIDENCE/samples.txt"
{
    uname -smr
    rustc --version
    sha256sum "$WAIT_TEST" "$AZAMI_BIN" | awk '{ print $1 }'
    nproc
    lscpu | awk -F: '/^Model name:/{sub(/^ +/, "", $2); print $2}'
} > "$journal"
sample() (
    cohort=$1
    id=$2
    arm=$3
    if [ "$arm" = b ]; then
        export AZAMI_HELD_CANDIDATE=1
    else
        unset AZAMI_HELD_CANDIDATE
    fi
    status=0
    mkdir "$EVIDENCE/$id"
    printf 'WATCH_CASE %s %s %s\n' "$cohort" "$id" "$arm" >> "$journal"
    AZAMI_HOT_WATCH="$cohort" AZAMI_TEST_WORKER_SQLITE_DIR="$EVIDENCE/$id" \
        timeout 90 "$WAIT_TEST" worker_connection::postgres_member_cli_round_trip_budget \
        --ignored --exact --nocapture > "$EVIDENCE/$id.log" 2>&1 || status=$?
    awk '/^WATCH_|^test result:/ {print}' "$EVIDENCE/$id.log" >> "$journal"
    printf 'WATCH_EXIT %s %s %s\n' "$cohort" "$id" "$status" >> "$journal"
    if [ "$status" -ne 0 ]; then
        tail -30 "$EVIDENCE/$id.log" >&2
        exit "$status"
    fi
    if [ "$cohort" = drain ]; then
        grep -q '^WATCH_DRAIN ' "$EVIDENCE/$id.log"
    else
        grep -q '^WATCH_SAMPLE ' "$EVIDENCE/$id.log"
    fi
)
for cohort in idle history mixed fast; do
    sample "$cohort" "${cohort}_warm_a" a
    sample "$cohort" "${cohort}_warm_b" b
    for pair in 1 2 3; do
        sample "$cohort" "${cohort}_aa_${pair}_1" a
        sample "$cohort" "${cohort}_aa_${pair}_2" a
        if [ "$((pair % 2))" -eq 0 ]; then order='b a'; else order='a b'; fi
        for arm in $order; do
            sample "$cohort" "${cohort}_ab_${pair}_$arm" "$arm"
        done
    done
done
sample drain drain_warm_a a
for pair in 1 2 3; do
    sample drain "drain_aa_${pair}_1" a
    sample drain "drain_aa_${pair}_2" a
done
