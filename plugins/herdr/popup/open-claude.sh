#!/bin/sh

exec "${HERDR_BIN_PATH:-herdr}" plugin pane open --plugin azami --entrypoint claude
