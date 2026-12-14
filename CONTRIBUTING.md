# Contributing to Atelier DE

The current focus is [native stabilization](ROADMAP.md). Keep changes small and reviewable; new visual effects and ecosystem expansion are deferred.

Use a branch and pull request targeting main. Describe the problem, changed behavior, tests actually executed, known limitations and recovery implications. Include a regression test when fixing a defect.

See [README](README.md) for build dependencies and nested startup. Run:

```sh
cargo check --workspace --all-targets
cargo test --workspace
cargo test -p atelier-compositor --features native-session
```

The native feature tests require additional development libraries; see the [implementation notes](docs/implementation-history.md) and CI workflow. A nested smoke test does not certify physical hardware. Use a spare local TTY only after the diagnostics in [the hardware report guide](docs/hardware-acceptance.md) pass.

Keep compositor policy independent of GUI toolkits. Use standard protocols where possible; optional shell capabilities must degrade gracefully. Do not widen privilege or expose a disabled security protocol without an explicit review and acceptance evidence.

Do not include credentials, personal paths, hardware serial numbers or private logs in reports. Avoid importing external assets or code until their terms and provenance are reviewed.


## Licensing and provenance

Contribute original work only if you have the right to submit it under GPL-3.0-or-later. Identify third-party material and its exact source, revision, license and notices; do not assume public availability gives permission to copy or relicense. Keep upstream terms intact and disclose generated or adapted material when provenance needs review.

See [LICENSING.md](LICENSING.md). Until adoption is reviewed and merged, do not claim existing code or assets are cleared for redistribution.
