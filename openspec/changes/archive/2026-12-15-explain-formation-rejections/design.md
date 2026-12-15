## Decisions

Map only the Team directory cursor rejection to the first-page recovery command. Keep the same authority, machine and page-size filters without echoing the rejected token.

Identify known ledger errors by status and stable code in the RPCs that emit them. Never classify a connection failure as a rejection. For oversized Reports use the local UTF-8 byte count and the existing server limit, then show the original write command and Command ID after explaining that the caller must provide shortened input. Never echo the body.

Distinguish a missing Role addition capability after successful wire negotiation from wire incompatibility and RPC failures. Keep the public code, exit status and local version check. Ask the Operator to update the server before retrying.
