#!/bin/sh
set -eu
if [ "$#" -ne 2 ]; then
    echo 'Usage: transport.sh HTTPS_ORIGIN OUTPUT' >&2
    exit 2
fi
origin=${1%/} output=$2
case "$origin" in https://*) ;; *) exit 2;; esac
format='%{exitcode}\t%{http_code}\t%{num_connects}\t%{time_namelookup}\t%{time_connect}\t%{time_appconnect}\t%{time_starttransfer}\t%{time_total}\n'
{
    printf 'case\tindex\texit\tstatus\tnew_connections\tdns_s\ttcp_s\ttls_s\tfirst_byte_s\ttotal_s\n'
    for index in $(seq 0 21); do
        printf 'fresh\t%s\t' "$index"
        /usr/bin/curl --silent --max-time 2 --proto '=https' -o /dev/null -w "$format" "$origin/" || :
    done
    for index in $(seq 0 21); do
        printf '%s\n' --output /dev/null --url "$origin/"
    done | xargs /usr/bin/curl --silent --max-time 2 --proto '=https' --write-out "$format" |
        awk '{printf "reused\t%d\t%s\n", NR-1, $0}'
} >"$output"
