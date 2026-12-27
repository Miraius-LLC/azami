---
name: azami-herdr
description: >-
  Use the Azami picker in Herdr and check pane context when managing an Azami
  seat. Invoke explicitly for Herdr-specific setup or recovery.
disable-model-invocation: true
---

# Use Azami in Herdr

- Run `azami member show` in the intended pane to confirm its active seat.
  Check the Team and Member before acting. A pane label selects a target and
  does not establish your identity.
- Open a workspace and select the intended source pane. Run `herdr plugin action invoke azami.open`, then leave review and confirmation to the person using the screen.
- An eligible Codex Member window can be selected before its conversation
  starts. If a pane is missing or ambiguous, check the Worker connection
  and verify the window before trying again.
- Use Azami Tasks and Messages to reach other agents. Use Herdr pane controls
  for navigation and inspection. Send agent instructions through Azami.
- After a conversation change or pane replacement, verify the acting seat
  again. A visible pane can still show an earlier observation. Use the
  recovery instructions returned by Azami and keep the original Command ID
  when checking whether a prior action completed.
- Run `azami node show` and compare the saved adapter socket with the
  socket of the Herdr session containing the pane. With Herdr enabled,
  a new service uses the absolute `socket` in `[plugins.herdr.worker]`,
  then `[worker].provider_socket` in the deployment file, then the
  discoverable default. To change the saved socket, set
  `[plugins.herdr.worker].socket` in the trusted user configuration, start
  Herdr at the new socket, and run `azami worker restart`. Verify the
  selected socket with `azami node show`.
- In a seated stock Codex pane, avoid `/clear`. Herdr may still report the
  old conversation until the next turn, which can delay deliveries.
