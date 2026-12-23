#!/bin/sh
set -eu
if [ "$#" -ne 5 ]; then
    printf 'Usage: sh run-live.sh CLI TEAM REPORTED_TASK PENDING_TASK OUTPUT\n' >&2
    exit 2
fi
cli=$1 team=$2 reported=$3 pending=$4 output=$5
fixture=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
mkdir "$output"
rustc --edition=2024 "$fixture/time-command.rs" -o "$output/time-command"
timer="$output/time-command"
"$cli" --version > "$output/version.txt"
shasum -a 256 "$cli" | awk '{print $1}' >> "$output/version.txt"
capture_load() { uptime | awk -F 'load average[s]?:' '{print $2}'; }
capture_load > "$output/start-load.txt"

commands() {
    awk '/^Commands:/{in_group=1;next} /^$/{in_group=0} in_group && /^  [a-z]/{print $1}'
}
{
    "$cli" --lang en help | commands
    "$cli" --lang en help setup |
        awk '/^Usage: azami [a-z-]+ \[OPTIONS\]/{print $3}'
    printf '%s\n' help
} | LC_ALL=C sort -u > "$output/roots.txt"
walk() {
    if [ "$#" -eq 1 ] && [ "$1" = help ]; then
        printf '%s\n' "$*"
    else
        children=$("$cli" --lang en "$@" --help | commands)
        if [ -z "$children" ]; then
            printf '%s\n' "$*"
        else
            for verb in $children; do walk "$@" "$verb"; done
        fi
    fi
}
while IFS= read -r object; do walk "$object"; done < "$output/roots.txt" > "$output/paths.txt"
printf '%s\n' 'team abandon-input' >> "$output/paths.txt"
LC_ALL=C sort -u "$output/paths.txt" > "$output/inventory.txt"
printf 'case\tindex\texit\tns\n' > "$output/live.tsv"
sample() {
    label=$1; shift
    i=0
    while [ "$i" -le 20 ]; do
        "$timer" "$label" "$i" "$cli" --lang en "$@" >> "$output/live.tsv"
        i=$((i + 1))
    done
}

sample root-help help
sample setup-help help setup
sample version --version
sample team-list team list --json
sample team-show team show --team "$team" --json
sample member-list member list --team "$team" --json
sample member-show member show --team "$team" --json
sample pane-list pane list --json
sample task-list task list --team "$team" --json
sample task-read task read "$reported" --team "$team" --json
sample task-wait-existing task wait "$reported" --team "$team" --timeout=1 --json
sample task-wait-timeout task wait "$pending" --team "$team" --timeout=1 --json
sample message-read message read --team "$team" --history --json
sample message-list message list --sent --team "$team" --json
sample worker-status worker status --json
sample skills-status skills status --json
sample skills-show skills show member
sample config-explain config explain --json
while IFS= read -r path; do
    # Inventory lines contain only clap command words.
    set -- $path
    sample "help-$(printf '%s' "$path" | tr ' ' '-')" "$@" --help
done < "$output/inventory.txt"
capture_load > "$output/end-load.txt"
