# Interactive floating windows

Floating normal mapped XDG toplevels accept move and eight resize edges only from the matching seat, exact active implicit click serial, and root of the original focused subsurface. A move or resize replaces the implicit click grab, clears ordinary pointer focus, and cannot be restarted from the same serial while the explicit grab is active. Grid, maximized, fullscreen and parked windows do not enter the operation.

Resize suggestions obey committed client size limits. Left/top anchoring follows actual window geometry on commits acknowledging the resize generation, rather than moving an old buffer to its suggested future size. Final configure clears Resizing; the anchor is retained until the final serial is committed. Starting another operation, destroying/unmapping the window or changing special placement clears obsolete anchors. Release ends the grab. Existing input quarantine cancels grabs on protected transitions; no secure-lock claim is made.

Tests cover constraint arithmetic, anchoring, extreme input and actual XDG move request/serial/release. Full resize wire tests, cancellation across hardware seat transitions, popup/decorations behavior and real applications are outstanding. This is a stacked PR based on the size-constraint changes; do not merge before its parent is validated.
