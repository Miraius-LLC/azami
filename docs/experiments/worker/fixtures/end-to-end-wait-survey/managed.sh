#!/bin/sh
set -eu
for sample in 0 1 2 3 4 5; do
    printf 'MANAGED_SAMPLE %s\n' "$sample"
    mise exec -- cargo test --locked -p azami --test worker_receipts managed_worker_replaces_child_after_installer_disconnect_and_preserves_receipt_socket -- --exact --nocapture
done
