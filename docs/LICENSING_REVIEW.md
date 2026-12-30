# Licensing and provenance review

Status: incomplete; maintainer selected GPL-3.0-or-later for Atelier-owned software; proposed adoption is pending contributor and third-party provenance review. The draft declares GPL-3.0-or-later in workspace metadata and inherits it in all ten crates; the declaration remains subject to the adoption gate. Public availability is not a redistribution grant.

Inspected root and ten crate manifests. Direct third-party dependencies include Smithay, GTK4 and gtk4-layer-shell bindings, Wayland client/protocols, material-color-utilities-rust, font8x8, xcursor, image, winit, zbus, Rust utilities and native library interfaces. The resolved transitive list must come from Cargo.lock and Cargo metadata, including optional features and target-specific dependencies; this is not a license compatibility determination.

| External input | Current provenance | Outstanding |
| --- | --- | --- |
| Bibata cursors | Upstream v2.0.7; optional download, documented GPL-3.0 | Verify upstream notices, license preservation and archive digest policy |
| GoogleDot cursors | Upstream v2.0.0; optional download, documented GPL-3.0 | Same |
| gtk4-layer-shell native CI source | Upstream tag v1.0.4 in CI | Verify upstream license and pin immutable source digest/commit |
| Community rices and SDDM themes | Third-party metadata or local inputs | Verify terms per item before redistribution; QML/scripts remain executable content |

Do not infer the project license from cursor assets. Maintainer must confirm copyright authority and approve compatibility review before distributing packages or accepting contributions under stated terms. Generate a resolved dependency/license inventory, check bundled assets and notices, and preserve applicable license text. No license compliance claim is made here.


The resolved Cargo.lock is now committed. The license-inventory workflow exports declared Cargo license metadata for review; it is not a compatibility verdict. See [policy](../LICENSING.md).

## Resolved inventory baseline

Initial CI run 49225339384 exported 373 packages (363 registry dependencies, 10 local crates). All registry packages had a declared license expression; all missing declarations were the ten local crates. No registry dependency declared GPL/AGPL as its sole license. The two r-efi versions offer MIT or Apache-2.0 as alternatives to LGPL-2.1-or-later. unicode-ident combines Unicode-3.0 with a choice of MIT or Apache-2.0. Legacy slash-separated dual-license expressions appear and require tool normalization. These observations are metadata, not file-level verification.

The proposed deny.toml checks acceptable SPDX expressions including the workspace declarations. The license-inventory workflow also generates per-crate CycloneDX 1.5 SBOMs across features and targets. The REUSE job is advisory until exact file-level copyright and licensing annotations are confirmed. SBOMs describe Cargo components, not a complete installed Linux system or redistributed binary/asset inventory.

Outstanding: contributor identity/rights, copied files, native libraries, fonts, optional downloads and release artifact notices. No license-compliance assertion is made.

Provenance, as stated by the maintainer on 2026-12-30: no source code was copied from other projects; the work, including this licensing draft, was produced with Codex, Claude Code and ChatGPT. REUSE.toml records the copyright line on that basis.
