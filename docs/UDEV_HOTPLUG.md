# Event-driven native DRM topology notifications

Atelier now registers Smithay's existing seat-scoped UdevBackend with the native calloop event loop instead of using it only for initial enumeration. The selected device's dev_t is compared with fstat on the seat-owned descriptor before monitoring begins. Only events for that exact device affect this generation. Changed notifications coalesce and trigger immediate topology revalidation before processing page flips; the periodic 500 ms fallback remains.

A selected-device removal or unexpected re-addition permanently latches descriptor loss. Normal presentation and explicit framebuffer retirement are blocked, and the session exits through its existing seat-release path. Protected sessions remain quarantined: once the selected device is lost, they stop querying or attempting black scanout on that descriptor. Equal numeric device IDs after reattachment do not reauthorize it. The notification source remains registered during quarantine and is removed before the seat descriptor is released.

Four policy tests cover coalescing, unrelated GPU events, removal followed by re-addition, and unexpected same-ID addition. The integration uses the pinned Smithay udev API and introduces no dependency or lockfile changes.

## Limitations

Udev notifications are asynchronous hints and do not provide atomic kernel topology snapshots or unique page-flip cookies. A changed event alone does not prove connector loss; the existing read-only snapshot decides whether the route must retire. Changes missed by both polling and notifications remain possible. No additional GPU is opened, no live output is reconfigured, and no automatic reconnection or safe multi-monitor lock guarantee is introduced. Descriptor replacement, workspace/window migration and physical reconnect testing remain prerequisites.
