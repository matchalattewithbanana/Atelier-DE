# Native hardware acceptance

Tracking issue: [#97](https://github.com/matchalattewithbanana/Atelier-DE/issues/97). This is a procedure and blank report, not evidence of a pass.

## Safety and prerequisites

Run the nested smoke first. Use a spare local text login with an independent recovery TTY. Never run Atelier as root or from your active graphical session for native tests. Do not install login files, change the display manager, or test on a machine whose session cannot be interrupted. Save work first. Native preview is limited to one already-active, unscaled, non-mirrored output; unsupported topology is blocked, not passed. Seat acquisition and presentation are not read-only; restoration can fail.

Read the full diagnostic descriptions in [implementation history](implementation-history.md#hardware-inventory). Start with the sysfs-only inventory, then perform these individually on the spare local TTY, stopping at the first failure:

```sh
cargo run -p atelier-compositor -- --probe-hardware
cargo run -p atelier-compositor --features native-seat -- --check-seat
cargo run -p atelier-compositor --features native-gbm -- --check-gbm
cargo run -p atelier-compositor --features native-gbm -- --check-render
cargo run -p atelier-compositor --features native-kms -- --check-kms
cargo run -p atelier-compositor --features native-kms -- --check-atomic
cargo run -p atelier-compositor --features native-input -- --check-input
```

Only after success and with recovery available, run the explicit one-frame preview:

```sh
cargo run -p atelier-compositor --features native-kms -- --present-test
```

Confirm the original display returns before attempting continuous native mode:

```sh
cargo run -p atelier-compositor --features native-session -- --native --socket wayland-atelier-native
```

Use another terminal in the same user session to connect a Wayland-native client to the explicit socket. Interrupt normally; verify restoration and cleanup. Never forcibly terminate as an ordinary test. On a failure, stop, recover through the independent TTY, and record the defect. Do not test secure locking: it is disabled.

## Report template (copy per host and commit)

- Commit:
- Distribution/kernel:
- GPU class/driver/Mesa:
- Display resolution/refresh/scale:
- Seat provider/session type:
- Build profile, Rust version:
- Diagnostic results and relevant redacted logs:
- Recovery outcome:
- Tester/date:

| Check | Outcome (not run/pass/fail/blocked) | Evidence or defect |
| --- | --- | --- |
| Startup, normal shutdown, framebuffer restoration | Not run | |
| Keyboard/pointer, workspace, dock, fullscreen, exclusive zones | Not run | |
| Panel/dock/widget blur, click-through, rebuilds | Not run | |
| Corners, shadows, borders, subsurfaces/popups, edge input | Not run | |
| Overrides, invalid settings, reduced motion, fades | Not run | |
| Effects off/on and frame/CPU/GPU/memory metrics | Not run | |
| Effects-disabled fallback and resource/socket cleanup | Not run | |

## Baseline measurements

For each supported display mode, compare the same release build, workload, driver, resolution, refresh and configuration, with effects disabled versus enabled. Record idle CPU and RSS (including shell separately), GPU utilization if available, frame-time distribution (including p50/p95/p99), dropped frames if measured, workload duration and tool versions. Use the existing optional frame diagnostics described in [implementation history](implementation-history.md#optional-frame-diagnostics); distinguish presentation timing from GPU execution time. Record at least three comparable runs, raw redacted data and any unavailable metrics; do not infer unavailable values. Include 1080p and 4K only where supported. An actual benchmark harness and baseline results remain outstanding.
