## Design

Subscribe before the initial status read. The Server sends the delivery ID after receipt persistence or when its commit outcome needs verification. A matching notification checks that recipient in the Ledger. An initial read covers commits before subscription. A receiver that lags rechecks outstanding recipients. A single recheck near the deadline covers commits without a notification, within the existing deadline. A disconnected Worker does not cancel the established wait. Only committed receipt state confirms a Role.

Use the existing delivery IDs and status reads. Advance and correction notices use the same wait. No protocol, migration, or CLI change is needed.
