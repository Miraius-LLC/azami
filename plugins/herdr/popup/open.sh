#!/bin/sh

if ! command -v azami >/dev/null 2>&1; then
    printf '%s\n' 'Azami popup could not open because azami is missing from PATH. Install the matching Azami build, then invoke azami.open again.' >&2
    exit 1
fi

if ! "${HERDR_BIN_PATH:-herdr}" plugin pane open --plugin azami --entrypoint picker; then
    printf '%s\n' 'Herdr could not open the Azami popup. Open a workspace and select a pane. Close any active modal, then invoke azami.open again.' >&2
    exit 1
fi
