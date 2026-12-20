## Terminal presentation

Keep the dot patterns and a parallel petal-layer mask under `assets/brand`.
One module in the executable maps the layers to the icon gradients and
draws the literal wordmark. The painter uses crossterm's existing terminal
color depth and NO_COLOR handling, and receives the output stream's TTY
state. A caller with a known background can select the matching SVG
wordmark color. With an unknown background, the terminal foreground is used.

The picker favors readable content over the header. If the available width
or height cannot fit the mark and a complete review, use a one-line title.
Setup uses the same renderer above the language choice, reserving room for
the checklist and its controls. The mark belongs to the interactive screen.
