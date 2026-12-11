+++
date = "2026-12-12"
area = "CLI"
title = "Explain Worker and Member provider socket selection"
status = "On hold"
experiment = "Set AZAMI_WORKER_PROVIDER_SOCKET and compare azami config explain --json with the Worker and Member resolution paths at 5b1e5050."
result = "The CLI explanation omits the socket and its source. Worker and Member startup use the shared Worker resolver, and Member commands can also discover an endpoint published by the running Worker. Performance: not measured."
reason = "Document how to trace the socket for this release. Revisit when an explicit Worker or Member explanation can use the same resolution and discovery code as the command it explains."
+++

Report the winning source for an environment override, an explicit
Worker deployment file, a running Worker's published path, and the Herdr
fallback. Check relative path resolution against the working directory
of the command or the directory of the deployment file. Preserve the
existing local CLI explanation and keep credential inputs out of the
output.
