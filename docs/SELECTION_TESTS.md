# Clipboard and drag admission regression tests

The native-session private wire harness now exercises the production wl_data_device dispatch through two distinct Wayland clients. It drives seat focus and pointer events directly, without a GPU, device or desktop socket.

Run: `cargo test --locked -p atelier-compositor --features native-session clipboard_` and `cargo test --locked -p atelier-compositor --features native-session drag_origin_must_match_active_implicit_grab`.

Coverage:
- An unfocused client cannot replace the selection; focus changes deliver MIME offers to the new client.
- Replacing and clearing a selection invalidates the prior source as expected.
- A receiver passes a real file descriptor with wl_data_offer.receive; the source receives it through SCM_RIGHTS and writes bytes that the receiver reads back.
- Drag admission requires a current pointer grab serial and exact origin surface. The pinned Smithay 0.7 dispatcher checks the serial but does not explicitly compare the origin in that path. Wrong-client/wrong-origin and wrong-serial requests must not replace the implicit grab. Valid initiation and release remain possible.

Limitations: direct seat focus and synthetic pointer events are not physical input acceptance. Selection serial validation, owner disconnect, stale offers and lock-transition isolation require additional coverage. Full cross-client drag negotiation, icon rendering, payload delivery, cancellation and touch drag remain outstanding. No primary-selection, host clipboard bridge, persistence or secure-lock claim. The private test harness's lock global remains test-only.
