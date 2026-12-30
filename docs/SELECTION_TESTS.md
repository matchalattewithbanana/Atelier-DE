# Clipboard and drag admission regression tests

The native-session private wire harness now exercises the production wl_data_device dispatch through two distinct Wayland clients. It drives seat focus and pointer events directly, without a GPU, device or desktop socket.

Run: `cargo test --locked -p atelier-compositor --features native-session clipboard_` and `cargo test --locked -p atelier-compositor --features native-session drag_origin_must_match_active_implicit_grab`.

Coverage:
- An unfocused client cannot replace the selection; focus changes deliver MIME offers to the new client.
- Replacing and clearing a selection invalidates the prior source as expected.
- A receiver passes a real file descriptor with wl_data_offer.receive; the source receives it through SCM_RIGHTS and writes bytes that the receiver reads back.
- Drag admission requires a current pointer grab serial and exact origin surface. The pinned Smithay 0.7 dispatcher checks the serial but does not explicitly compare the origin in that path. Wrong-client/wrong-origin and wrong-serial requests must not replace the implicit grab. Valid initiation and release remain possible.

Limitations: direct seat focus and synthetic pointer events are not physical input acceptance. Stale offers require additional work (see below). Full cross-client drag negotiation, icon rendering, payload delivery, cancellation and touch drag remain outstanding. No primary-selection, host clipboard bridge, persistence or secure-lock claim. The private test harness's lock global remains test-only.


## Drag lifecycle and source cleanup

Additional private tests exercise copy-action negotiation, target enter/drop/leave, source drop-performed and finish notifications, a real fd payload transfer, rejected MIME cancellation, pointer departure cancellation, repeated drag start, and clearing a disconnected clipboard owner on the next focus transition. These are not hardware tests. The exact-origin and current-pointer-focus checks apply to the existing pointer seat only.

### Outstanding selection security limitation

In pinned Smithay v0.7.0, clipboard offer objects are created with private ObjectData in selection/offer.rs. Receive checks the stored source's MIME list, not current selection identity, focus or protected-session state. Clearing a selection cancels the old source but does not itself revoke every already-issued offer. The compositor's existing wl_data_device Dispatch guard does not intercept those private offer callbacks. An upstream fix or owned offer implementation with explicit generation/revocation policy is needed before treating the lock boundary as secure. Primary selection uses the same underlying offer machinery; do not expose it until its policy and tests are addressed. No lock protocol registration, primary selection, drag icon rendering or claim of stale-offer isolation is introduced by this PR.

## Lock boundary and serial gaps

`clipboard_is_cleared_and_frozen_across_lock` checks that locking cancels the selection source and that a selection set while locked does not appear after unlock. Owner disconnect is covered by `clipboard_owner_disconnect_clears_focused_receiver`.

A selection request is ignored if its serial is older than the last accepted one, or was never issued (`clipboard_rejects_older_selection_serial`, `clipboard_rejects_unissued_serial_without_blocking_later_requests`). This orders requests only; it does not prove a serial came from that client's own input event.

One ignored test reproduces an open gap and fails today: `clipboard_offer_is_revoked_by_lock`. An offer issued before the lock can still ask its old source for data.

Run it with `cargo test --locked -p atelier-compositor --features native-session clipboard_ -- --ignored`. The session-lock global must stay disabled while it fails.
