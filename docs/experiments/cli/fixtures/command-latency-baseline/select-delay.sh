#!/bin/sh
set -eu
if [ "$#" -lt 2 ]; then
    printf 'Usage: sh select-delay.sh BASELINE.tsv COHORT.tsv ...\n' >&2
    exit 2
fi
baseline=$1
shift

# Each diagnostic file starts with a cohort and contains the summarizer columns.
awk -F '\t' -v base="$baseline" '
    FILENAME == base {
        if (FNR>1 && ($6>=100 || $7>=100)) {
            key=$1 FS $2 FS $3
            keys[++rows]=key
            median[key]=$6
            p95[key]=$7
        }
        next
    }
    FNR>1 {
        key=$1 FS $2 FS $4
        if (key in median) {
            seen[key]++
            if (seen[key]==1 || $5+0>longest[key]+0) {
                longest[key]=$5
                selected[key]=$3
                phases[key]=$6 FS $7 FS $8 FS $9 FS $10 FS $11 FS $12 FS $13 FS $14
            }
        }
    }
    END {
        print "cohort\tcase\texit\tbaseline_p50_ms\tbaseline_p95_ms\ttraces\tselected\twall_ms\tstartup_ms\tconnect_ms\trpc_ms\tlocal_ms\twait_ms\tother_ms\trpc_count\tlocal_provider_ms\tclose_push_ms"
        for (i=1; i<=rows; i++) {
            key=keys[i]
            if (!seen[key]) {
                print "No trace for " key > "/dev/stderr"
                missing=1
                continue
            }
            print key FS median[key] FS p95[key] FS seen[key] FS selected[key] FS longest[key] FS phases[key]
        }
        if (missing) exit 1
    }
' "$baseline" "$@"
