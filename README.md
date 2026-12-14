# Atelier DE — Native desktop

An independent Rust/Smithay Wayland desktop, designed for replaceable shells and independently installable components. See [ecosystem vision](VISION.md).

**Status: experimental 0.1.0-alpha.1.** Not a supported daily-driver or login session. Physical hardware acceptance is open in [#97](https://github.com/matchalattewithbanana/Atelier-DE/issues/97).

## What works today

The following describes implemented paths and documented limitations, not a fresh audit of the source or a hardware test report.

| Area | Status |
| --- | --- |
| Nested Wayland server, launcher, settings, supervised session | Implemented; automated nested smoke workflow exists |
| Native DRM/GBM/KMS and libinput | Experimental; single already-active, unscaled, non-mirrored output only |
| Layer-shell panel, dock, wallpaper, widgets, window effects, cursor themes | Implemented paths; graphical and physical acceptance pending |
| Manager, customization registry, discovery and recovery tooling | Partial; see implementation notes |
| Secure session lock | Disabled; not advertised |
| Multi-output/hotplug, fractional scaling, Xwayland | Not supported as acceptance claims |
| Clipboard/DnD, portals, IME, accessibility, advanced input | Incomplete or not established |
| Production login, suspend/resume and VT switching | Not supported as acceptance claims |

## Try the nested session

Use a Linux graphical host, stable Rust, Cargo and native development libraries. On Arch/CachyOS, install missing dependencies explicitly:

```sh
sudo pacman -S --needed rust base-devel pkgconf wayland libxkbcommon libxkbcommon-x11 mesa gtk4
```

On Debian/Ubuntu use a current stable Rust toolchain and:

```sh
sudo apt install build-essential pkg-config libwayland-dev libxkbcommon-dev libxkbcommon-x11-0 libegl1-mesa-dev libgl1-mesa-dev libgtk-4-dev
```

```sh
cargo build --workspace
cargo test --workspace
./target/debug/atelier-session --nested
```

Connect a Wayland-native client using the printed socket name from another terminal in the same user session. Close the nested host window or interrupt the supervisor to stop. Use `--no-shell` for compositor-only testing. Some applications may activate an existing host instance through D-Bus.

Do not install a native login session or launch native mode in your existing graphical session. Follow the [hardware acceptance guide](docs/hardware-acceptance.md) for experimental spare-TTY tests.

## Development

The workspace contains compositor, session, shell, settings, config, services, notifications, manager, recovery-auth and recovery-locker crates. Shell and compositor independence is a core design constraint.

- [Current stabilization roadmap](ROADMAP.md)
- [Architecture and boundaries](docs/architecture.md)
- [Contributing and tests](CONTRIBUTING.md)
- [Hardware acceptance and measurements](docs/hardware-acceptance.md)
- [Detailed implementation history and diagnostic commands](docs/implementation-history.md)

The CI workflow exercises compilation, Rust tests, feature-specific builds and software-rendered nested smoke. These do not substitute for physical GPU, input or security acceptance.

## Licensing and distribution

Root project licensing and third-party asset provenance require maintainer clarification. Do not infer redistribution permission from public repository visibility. Distribution packaging and verified screenshots are outstanding.
