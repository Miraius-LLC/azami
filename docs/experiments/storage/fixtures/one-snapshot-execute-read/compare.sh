#!/bin/sh
set -eu
if [ "$#" -ne 4 ]; then
    printf 'Usage: sh compare.sh PG_BIN BASE_BUILD_JSON CANDIDATE_BUILD_JSON OUTPUT\n' >&2
    exit 2
fi
pg=$1 base=$2 candidate=$3 output=$4
here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
census="$here/../../../cli/fixtures/all-commands-census"
mkdir "$output"
for pair in baseline-1 candidate-1 candidate-2 baseline-2; do
    case "$pair" in baseline-*) build=$base ;; *) build=$candidate ;; esac
    probe=$(jq -er 'select(.reason=="compiler-artifact" and .target.name=="cli_smoke" and .executable!=null)|.executable' "$build")
    cli=$(jq -r 'select(.reason=="compiler-artifact" and .target.name=="azami" and .executable!=null)|.executable' "$build" | tail -1)
    sh "$census/run.sh" "$pg" "$probe" "$cli" "$output/$pair" 12 base-1
done
