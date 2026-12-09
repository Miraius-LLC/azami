+++
date = "2026-12-09"
area = "Checks"
title = "Isolate OpenSpec validator output"
status = "Adopted"
experiment = "Compare inherited output with separate validator pipes in xtask. Use blocking parent stdout and stderr pipes and a validator fixture that switches its own output to nonblocking. Verify both parent pipes, stream routing, and successful and failing validator exits."
result = "The inherited-output fixture made both parent pipes nonblocking. Acceptance requires both pipes to stay blocking, both streams to reach the corresponding output, and a nonzero validator exit to stop the check. Runtime cost not measured."
reason = "Prevent the validator from changing the file status flags seen by later checks when their shared output is a pipe."
+++

Run the workspace check with piped output and pipe failure propagation:

```sh
set -o pipefail
mise run check 2>&1 | cat
```

The validator uses the same command and strict validation arguments.
`xtask` buffers the validator's two streams on separate pipes and forwards
them after the child exits. Later tools still stream their own output.
The isolated check adds no configuration or dependency.
