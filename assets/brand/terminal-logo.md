# Terminal logo assets

The horizontal and stacked marks adapt the rotated petal paths in
[azami-icon.svg](azami-icon.svg) to Braille's two-by-four dot grid.
The setup versions retain the three visible petal layers. The picker
versions simplify the silhouette to fit three lines. Both draw the
wordmark as the literal text `Azami`.

Each row of a terminal asset contains the display text, a `|` separator,
and one paint marker per character. `o`, `m` and `i` refer to the
SVG's outer, middle and inner gradients, respectively. `c` marks the
flower center, `w` the wordmark, and `.` unpainted space. The renderer
uses the wordmark colors from [the light SVG](azami-logo.svg) and
[the dark SVG](azami-logo-dark.svg) when the background is known.
