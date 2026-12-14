# Native DRM completion routing

The current native loop reads one bounded DRM event batch on each iteration, even when no flip is pending. The batch groups page-flip events by CRTC; consuming one CRTC does not consume another. An event for the current route with no outstanding submission, or multiple completions for one route in the same batch, fails closed. Unmatched routes are not queued for later submissions. A matching completion must also match the expected primary-plane framebuffer before the retained slot is released; protected completion retains the stronger existing full-route verification.

Tests cover mixed CRTC batches, idle and duplicate completion rejection, foreign-route isolation and bounded duplicate counts. The existing two-slot scheduler, timeout, seat continuity, route-change restart and deferred cleanup remain in place.

## Scope and limitation

Pinned drm 0.14.1 exposes a page flip's CRTC and sequence but does not expose an atomic submission cookie through its safe atomic commit/PageFlipEvent interface. Framebuffer property verification is necessary but not a unique submission identity. This implementation cannot distinguish an arbitrary delayed event for a reused CRTC from a new completion on that same CRTC. It does not permit live CRTC reuse or restart a lost route on the same descriptor. Before hotplug recovery, establish a verifiable submission/descriptor generation policy (or a cookie-capable event API) and route retirement/drain semantics. Do not use this batch model alone to claim stale-event safety across hardware reconfiguration.

No multi-output modesetting, framebuffer allocation or aggregate protected-frame acknowledgment is introduced. Current runtime remains one native route; physical acceptance is outstanding.
