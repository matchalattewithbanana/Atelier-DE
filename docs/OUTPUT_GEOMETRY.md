# Output geometry foundations

Atelier currently owns one live output. The output-geometry policy now consumes the existing Smithay Space mapping instead of maintaining a parallel registry. Each logical region includes its global origin and Smithay's mode/transform/scale conversion.

Relative pointer motion projects onto the nearest valid mapped output region, preserves subpixel coordinates within regions, supports negative origins and excludes gaps. Equal distances use iteration order. Absolute input stays bound to the primary output; its transformed local coordinates are translated into global space. Empty regions and nonfinite points are ignored.

Tests cover existing single-output clamping, adjacent outputs, negative origins, staggered outputs, gaps, deterministic ties, absolute translation and unavailable/invalid regions. The tests describe a geometry contract, not working multi-monitor hardware. Future output removal should reproject the current pointer immediately; this patch only projects on motion.

## Remaining migration

- Keep Smithay output identity and geometry canonical; maintain backend DRM connector/CRTC ownership separately.
- Move fullscreen and exclusive-zone placement to per-output logical geometry and global work areas.
- Define workspace affinity and migration when outputs disappear, including focus and grab cancellation.
- Allocate render targets and presentation scheduling per output; account for transforms and fractional scales.
- Add hotplug reconciliation, mixed refresh and DPI tests, and physical acceptance before exposing multi-output as supported.

No additional output is registered by this PR. It does not change mode setting, framebuffer ownership, rendering, workspace topology or secure-lock behavior.
