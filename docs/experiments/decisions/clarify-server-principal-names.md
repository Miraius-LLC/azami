+++
date = "2026-12-12"
area = "Server"
title = "Clarify server principal names"
status = "Adopted"
experiment = "Name extension lookup and credential authentication according to their distinct roles. Preserve the read and write authorization paths."
result = "Read handlers use principal_from_request_extensions. Write handlers use authenticate_run_principal. The existing authorization paths and rejection mapping are unchanged."
reason = "Names now distinguish extracting an authenticated principal from authenticating credentials."
+++
