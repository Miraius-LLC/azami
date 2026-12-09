# Worker connection recovery

The runtime fixture in `apps/azami/tests/cli_smoke.rs` uses the public
server, an isolated SQLite database, and the Worker's saved enrollment.
It reuses the Worker enrollment and restart setup.

```sh
cargo test --locked -p azami --test cli_smoke worker_enrollment_is_operator_only_single_use_and_survives_server_restart
```

| Transition | Expected outcome |
| --- | --- |
| Compatible connection replacement | The Node is unchanged, the generation changes, and the old stream and heartbeat are fenced. |
| Server restart | A fresh Client using the same saved enrollment connects to the same Node through a new generation. |
| Stream disconnect | Dropping the active subscription retires that generation. A bounded heartbeat probe observes retirement. |
| Worker restart | Two Worker runs reload the saved enrollment, each opens a subscription, and both report the same Node with different generations. |

The Worker runs synchronize on the subscription-open callback before
shutdown. Timeouts bound failures. They do not define the expected
ordering. The fixture does not send agent messages.

Receipt replay is tracked separately. Once the server records durable
Delivery Receipts, retry the same receipt and command ID through a new
generation and check that the durable record contains one Event. This
fixture does not measure reconnect latency.
