# Output geometry foundations

Atelier currently owns one live output. The output-geometry policy now consumes the existing Smithay Space mapping instead of maintaining a parallel registry. Each logical region includes its global origin and Smithay's mode/transform/scale conversion.

Relative pointer motion projects onto the nearest valid mapped output region, preserves subpixel coordinates within regions, supports negative origins and excludes gaps. Equal distances use iteration order. Absolute input stays bound to the primary output; its transformed local coordinates are translated into global space. Empty regions and nonfinite points are ignored.

Tests cover existing single-output clamping, adjacent outputs, negative origins, staggered outputs, gaps, deterministic ties, absolute translation and unavailable/invalid regions. The tests describe a geometry contract, not working multi-monitor hardware. Mode changes now reproject the current pointer immediately when it falls outside mapped geometry. Actual output removal still needs its own reconciliation path.

## Remaining migration

- Keep Smithay output identity and geometry canonical; maintain backend DRM connector/CRTC ownership separately.
- Extend the primary output's logical fullscreen and global work-area placement to independently assigned outputs.
- Define workspace affinity and migration when outputs disappear, including focus and grab cancellation.
- Allocate render targets and presentation scheduling per output; account for transforms and fractional scales.
- Add hotplug reconciliation, mixed refresh and DPI tests, and physical acceptance before exposing multi-output as supported.

No additional output is registered by this PR. It does not change native mode setting, framebuffer ownership, rendering, workspace topology or secure-lock behavior.

## Logical work areas

Fullscreen now uses the mapped logical rectangle instead of raw mode pixels. Normal grid and maximized placement translate the layer map's local non-exclusive zone to global logical coordinates and clip it to the output. Layer input hit testing includes the output origin. Tests cover translated and clipped work areas, a Smithay Space with a negative origin and scale 2, and pointer reprojection after shrinking the current output. No additional native scale or output is enabled; rendering and mode selection remain single-output.
