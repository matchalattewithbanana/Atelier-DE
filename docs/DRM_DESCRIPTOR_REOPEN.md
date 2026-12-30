# DRM descriptor reacquisition diagnostic

On a spare local text TTY (no active graphical session, no sudo), build with native-session and run:

```sh
cargo run --locked -p atelier-compositor --features native-session -- --check-drm-reopen
```

This opt-in diagnostic performs exactly two sequential seat-mediated DRM open/inspect/close cycles for the selected seat device. It checks device identity with fstat, enables descriptor-local atomic/universal-plane capabilities, queries the normalized topology, and rejects unexpected queued page-flip events. The old descriptor is closed successfully before the next acquisition. A failed open, inspection, close, seat continuity check, selected-device event, or different topology terminates the diagnostic. The udev monitor remains registered across both cycles. No renderer, native slot, framebuffer registration, modeset, Wayland socket or input dispatch is created. Four mock lifecycle tests cover successful sequencing and open/inspection/release failure.

The check is a prerequisite for descriptor replacement, not automatic reconnect. Numeric file descriptors can be reused and matching device IDs/topology do not prove independent kernel file descriptions or event queues; libseat provider behavior must be verified separately. Checking for queued events is an observation, not proof that no delayed event can arrive. No stale frame, resource or protection token is transferred between acquisitions. Real recovery still needs a verified independent descriptor/event generation and safe scanout ownership, and protected sessions must not automatically resume. Physical testing remains outstanding.
