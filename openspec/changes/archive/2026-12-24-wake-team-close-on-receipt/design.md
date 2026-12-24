## Design

Subscribe before the initial status read. The Server sends the delivery ID
after receipt persistence or when its commit outcome needs verification.
A matching notification checks that recipient in the Ledger. The first read
covers commits before subscription. A receiver that lags rechecks outstanding
recipients. A single recheck 100 ms before the deadline covers commits without
a notification. The absolute deadline bounds that read and the wait.
A disconnected Worker stays subject to the established wait. Only committed
receipt state confirms a Role.

Advance and correction notices share the wait and its existing delivery IDs
and status reads.
