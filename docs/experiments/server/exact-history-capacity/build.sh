#!/bin/bash
# Run from the pinned checkout with the production diff selected for this arm.
set -euo pipefail
: "${AZAMI_TRIAL_TARGET:?private or approved shared Cargo target directory}"
: "${AZAMI_TRIAL_BIN:?destination of the disposable release executable}"
fixture=docs/experiments/server/exact-history-capacity
temporary=$(mktemp -d /var/tmp/azami-history-build.XXXXXX)
cp packages/storage/src/ledger.rs "$temporary/ledger.rs"
cp packages/storage/src/ledger/writer_history.rs "$temporary/history.rs"
cp apps/server/src/lib.rs "$temporary/server.rs"
restore() {
    cp "$temporary/ledger.rs" packages/storage/src/ledger.rs
    cp "$temporary/history.rs" packages/storage/src/ledger/writer_history.rs
    cp "$temporary/server.rs" apps/server/src/lib.rs
    rm "$temporary"/{ledger,history,server}.rs
    rmdir "$temporary"
}
trap restore EXIT
cat "$fixture/storage-overlay.rs" >> packages/storage/src/ledger.rs
cat "$fixture/history-overlay.rs" >> packages/storage/src/ledger/writer_history.rs
cat "$fixture/server-overlay.rs" >> apps/server/src/lib.rs
python3 - <<'PY'
from pathlib import Path
server = Path("apps/server/src/lib.rs")
source = server.read_text()
seed = "\n    let storage = Arc::new(storage);"
ready = "\n    phase.send_replace(ServerPhase::Ready);"
assert source.count(seed) == source.count(ready) == 1
source = source.replace(seed, seed + """
    if std::env::var_os("AZAMI_MEMORY_PROBE_SEED").is_some() {
        return memory_probe_seed(Arc::clone(&storage)).await;
    }""")
source = source.replace(ready, ready + """
    if let Some(directory) = std::env::var_os("AZAMI_MEMORY_PROBE_DIR") {
        tokio::spawn(memory_probe_collect(Arc::clone(&storage), directory.into()));
    }""")
server.write_text(source)
PY
cargo build --locked --release --target-dir "$AZAMI_TRIAL_TARGET" -p azami --bin azami
cp "$AZAMI_TRIAL_TARGET/release/azami" "$AZAMI_TRIAL_BIN"
