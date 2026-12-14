# Native desktop stabilization

Goal: a daily-driver desktop, with independently usable compositor and shell. [VISION.md](VISION.md) remains the ecosystem direction, not a support claim.

Until the foundational gates pass, freeze new effects, community marketplace expansion and login theme polish. Existing capabilities receive fixes and security maintenance.

| Priority | Deliverables | Exit gate |
| --- | --- | --- |
| P0 | Hardware acceptance, reproducible dependency resolution, licensing, documentation, baseline measurements | [#97](https://github.com/matchalattewithbanana/Atelier-DE/issues/97) evidence and repository hygiene verified |
| P1 | Output management/hotplug, scaling, Xwayland, clipboard/DnD, constrained move/resize, input devices | Protocol regression tests and physical output/input tests |
| P2 | Secure session locking, seat pause/resume, VT switching, suspend, login entry, local IPC access policy | Adversarial lock tests and real seat/recovery validation; no production login before these pass |
| P3 | Portals, consent-based PipeWire capture, text input/IME, accessibility | Interoperability and permission tests with real clients |
| P4 | Renderer simplification, performance, long-running recovery | Published repeatable baseline and regression limits derived from evidence |
| P5 | Arch/CachyOS packages, installation, real screenshots/demo | Clean installation/rollback on supported hosts |
| P6 | Studio and catalog expansion | Foundations stable; separate optional products |

P0 physical testing can run alongside implementation of P1–P3, but no release may bypass the relevant physical gate. The single-output #97 baseline does not certify future multi-output or secure locking.

## Evidence policy

- Automated compilation/unit tests, nested graphical smoke, and physical hardware acceptance are separate evidence classes.
- Record commit, machine class, driver, kernel, display mode, test procedure and outcome. Use [the hardware report template](docs/hardware-acceptance.md).
- Untested is not passed. A blocked or failed gate stays open, with a defect or limitation linked.
- Do not advertise secure locking or ship production display-manager registration while their gates are open.
- Do not claim performance improvements without comparable measurements.
- Root LICENSE selection and third-party asset provenance require maintainer review; do not infer project licensing from assets.
- Generate and commit a genuine Cargo.lock, then enforce locked builds in CI. Do not invent a dependency resolution.
