---
name: azami-herdr
description: >-
  Use explicitly to open the Azami Picker in Herdr or check a pane's Azami seat.
disable-model-invocation: true
---

# Use Azami in Herdr

Run `azami member show` in the intended pane to verify the Team and Member.
Repeat after a conversation change or pane replacement.

Select the source pane and run `herdr plugin action invoke azami.open`.
Let the person at the screen select seats and confirm changes. Use Azami
Tasks and Messages for agent instructions.

Picker can seat an eligible Codex Member before its first conversation.
Wait for the window list to finish loading. If a row is missing, check
`azami node show`, verify the Herdr session and its socket, and refresh
Picker with R. Check the result before retrying a change and keep its
original Command ID.

Avoid `/clear` in a seated stock Codex pane. Herdr may still report the
previous conversation until the next turn.
