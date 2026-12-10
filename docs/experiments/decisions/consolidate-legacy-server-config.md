+++
date = "2026-12-10"
area = "Configuration"
title = "Consolidate legacy server configuration parsing"
status = "Adopted"
experiment = "Pin the versionless timing-key diagnostic, server file precedence, and redaction in tests before moving the unversioned parser into azami-config."
result = "The same tests check that the server reads legacy settings, clients ignore them, and versioned settings, deployment files, and environment overrides retain their precedence. Versionless global timing keys still report MissingVersion. Runtime impact was not measured."
reason = "One unversioned schema keeps detection and decoding aligned. The server consumes decoded settings and still applies deployment-time environment and listener overrides."
+++

Treat any change to the legacy timing-key diagnostic as a separate
proposal. A diagnostic that directs operators to the deployment file
would be clearer, but it would change the existing failure contract.
