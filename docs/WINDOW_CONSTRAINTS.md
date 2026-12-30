# Window size policy

The compositor reads double-buffered xdg_toplevel min/max size hints from committed SurfaceCachedState. Each axis is independent; zero is unconstrained. Normal tiled clients with a maximum smaller than their cell are centered inside the inset tile. If any minimum exceeds its cell, or the grid cannot be allocated, the normal windows fall back together to a client-sized cascade (xdg configure size zero). This avoids partially applying a broken grid or requesting a huge client-supplied minimum. Cascade overlap and oversize client buffers remain possible; the compositor does not enforce client compliance with configure suggestions. Once hints or output geometry permit tiling, it restores the grid.

The cache tracks committed hints for active normal grid windows only. Unchanged commits do not trigger reflow. Fullscreen and maximized policy is unchanged. Floating interactive move/resize, edge anchoring across configure/ack/commit, popup positioning and multi-output work areas are separate milestones.

Tests include axis independence, zero hints, centering, impossible minima, contradictory/extreme hints, and an in-process xdg protocol test for commit timing, fallback, recovery and redundant configures. Run cargo test --locked -p atelier-compositor --features native-session. These tests do not constitute physical acceptance.
