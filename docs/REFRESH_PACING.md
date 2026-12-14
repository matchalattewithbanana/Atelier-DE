# Native refresh pacing

Each OutputPresentation now owns a refresh-dependent event wait policy. The mode's reported refresh in millihertz determines a pending-flip polling budget of one quarter of the nominal period, clamped to 1–8 ms. Known dirty work with an available slot skips the fixed polling delay. Idle polling remains bounded at 8 ms to service Wayland and DRM descriptors not yet registered as readiness sources. An outstanding flip limits the wait to its remaining one-second timeout.

Verified hardware page flips, not software timers, remain the sole authority for releasing scanout slots. There is no artificial FPS cap, speculative buffer reuse or claim of vblank phase prediction. The native loop retains seat checks, CRTC dispatch, protected-route verification and explicit retirement. Mode refresh is currently derived from DRM's integer vrefresh; exact timing, VRR and fractional refresh require future work.

Four deterministic tests cover different nominal refresh rates, dirty and idle work, timeout boundaries and invalid/extreme rates. Actual multi-output scheduling still requires a shared readiness-driven event loop with independent native routes. Increased pending polling may raise CPU wakeups; measure before claiming power or latency improvements. Physical mixed-refresh acceptance remains outstanding.
