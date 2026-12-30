# P1 compositor foundation audit

Scope: source inspection of compositor Cargo.toml, main.rs, state.rs, layout.rs, nested.rs, input_router.rs and nested smoke, with KMS route search. No new hardware or client behavior claims.

| Area | Source evidence | Next implementation and acceptance |
| --- | --- | --- |
| Clipboard | DataDeviceState created; keyboard focus routed to set_data_device_focus; custom dispatch blocks SetSelection when desktop input is unavailable | Two independent clients: set, offer, transfer MIME payload via fd, replace, owner disconnect, focus isolation, lock boundary; distinguish host clipboard bridge (not implemented as a claim) |
| Drag and drop | ClientDndGrabHandler uses defaults; server send handler empty; StartDrag guarded by desktop input readiness | Validate client serial/origin and grab lifecycle, accept/reject/cancel and payload transfer, cursor/drag icon, workspace and focus behavior. No server-originated drag or drag-icon support claim |
| Output | Atelier owns one Output; space maps it at (0,0); resize uses integer scale 1 and normal transform | Introduce output identity/geometry model without changing native backend; test negative logical origins, scale transforms and output-local zones. Then support independently owned KMS routes, hotplug and recovery |
| Workspaces | Four global workspaces; parked window vectors and active index; reflow uses a single layer map | Define per-output policy before changing storage, preserve focus and IDs when output removed, test migration and geometry |
| Tiling | spaced_grid computes geometry; reflow sends tile size without consulting xdg min/max; fullscreen/maximize use current mode/zone | Add pure size-constraint policy and test impossible constraints, then use cached client hints with bounded reconfigure; avoid overlap or silently violating minima |
| Move/resize | No XdgShellHandler move_request/resize_request overrides in inspected state; input has pointer focus and implicit grabs | Implement serial/seat/origin-validated interactive grabs, cancel on destruction/workspace/seat transitions, apply geometry constraints |
| Xwayland | Smithay dependency enables nested/desktop/Wayland frontend, not Xwayland; state manages Wayland windows | Separate Xwayland lifecycle, XWM readiness, focus/stacking, selection bridging, display environment and cleanup; opt-in until tests pass |
| Input | Keyboard/pointer installed; no touch capability added in constructor; tablet handler used for cursor-shape integration | Add actual touch/tablet event routing and gesture arbitration, not just globals |
| Lock | State guards desktop requests; nested registry must not advertise secure lock | Keep disabled; independent adversarial and physical acceptance required |

## Implementation order

1. Expand nested protocol smoke and add two-client clipboard/drag behavioral tests using isolated Wayland sockets.
2. Introduce pure window constraints and validated interactive move/resize.
3. Extract output geometry and workspace policy from the one-output state before changing native KMS ownership; regression tests for current one-output behavior.
4. Build optional Xwayland lifecycle on a separate branch, with app and selection integration tests.

These tracks can be developed in parallel where boundaries are explicit, but hardware release gates remain mandatory. Registry advertisement is not proof of behavioral conformance. The nested smoke now checks advertised data-device and xdg-output globals, absence of the session-lock global, and task inventory cleanup.
