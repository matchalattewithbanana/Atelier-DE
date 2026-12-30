# Native architecture and stabilization gates

Atelier-DE is an independent Rust workspace. MangoWM, Hyprland and Niri integrations remain separate compatibility/distribution projects, not runtime dependencies or fallback engines.

## Component boundaries

- **Compositor:** Wayland protocol state, surface lifecycle, focus, input dispatch, output, frame scheduling and window policy. Hardware access belongs in backend adapters rather than shell code.
- **Shell:** presentation and application discovery via standard Wayland interfaces; optional compositor-specific contracts must degrade gracefully. The compositor must also support shell-free use.
- **Session:** supervised lifecycle of its own children, socket readiness and bounded restart/recovery. Not a privileged service manager.
- **Settings/config:** versioned shared preferences, validation, XDG paths and atomic persistence. Privileged actions need explicit authorization.
- **Services/notifications:** separately usable desktop services; prefer established D-Bus interfaces over custom protocols.
- **Manager:** installation/deployment and customization workflows, compatibility checks and recovery; not required for compositor operation.
- **Recovery auth/locker:** isolated authentication and recovery boundaries; these do not establish production secure locking.

Keep dependencies explicit: GUI toolkits do not belong in the compositor, and the shell/settings must not link compositor internals. A typed native IPC may supplement standard protocols for unsupported operations; same-user access alone is not a production authorization boundary.

## Implementation and validation

The nested backend, native seat/DRM/GBM/KMS paths, input routing, optional layer-shell surfaces and experimental appearance features have progressed beyond the original bring-up plan. See [implementation history](implementation-history.md) for detailed development snapshots. These are not current support guarantees. Source-level verification and physical acceptance are separate.

Native continuous presentation currently targets one already-active, unscaled, non-mirrored output. Multi-output, hotplug, scaling and recovery across seat changes need their own validation. Secure session-lock groundwork remains disabled; do not register the protocol or expose a lock action without the security gates in [SESSION_LOCK.md](SESSION_LOCK.md).

## Gate hierarchy

1. Compilation and automated regression tests.
2. Isolated nested graphical smoke and protocol behavior.
3. Physical GPU, input, framebuffer restoration and measured performance on supported topology ([#97](https://github.com/matchalattewithbanana/Atelier-DE/issues/97)).
4. Expanded output, session/security and application interoperability acceptance.
5. Packaging, login registration and daily-driver readiness.

Each gate requires recorded evidence for the tested commit. Passing a lower gate is not proof of a higher gate. The [roadmap](../ROADMAP.md) defines active priorities; the [hardware guide](hardware-acceptance.md) defines the baseline physical procedure. New visual effects are deferred until foundations are stable.

## Independent development

Use `cargo run -p atelier-settings` or `cargo run -p atelier-shell` on an existing desktop when appropriate. Keep shared contracts small and avoid a monolithic cross-process state object.
