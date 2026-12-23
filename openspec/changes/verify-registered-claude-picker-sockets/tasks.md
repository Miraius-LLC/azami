# Tasks

## 1. Verify custom Claude sockets

- [ ] 1.1 Reuse the isolated real Claude Code fixture to reproduce the duplicate Picker rows for two registered custom sockets. Require one eligible row per process and a native round trip.
- [ ] 1.2 Reuse registration, Unix peer and foreground revalidation for a custom socket when the default is absent. Verify that an unconfirmed socket cannot establish the counterpart.
- [ ] 1.3 Run the targeted real Claude Code fixture and one standard workspace check.

## 2. Verify late configuration discovery

- [ ] 2.1 On the integration branch containing late configuration discovery, launch Claude after the Worker's first observation. Confirm that both the default and alternate configuration directories produce one eligible row per window.
