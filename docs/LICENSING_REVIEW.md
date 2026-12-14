# Licensing and provenance review

Status: incomplete; maintainer selected GPL-3.0-or-later for Atelier-owned software; proposed adoption is pending contributor and third-party provenance review. The root workspace still has publish=false and no license declaration. Public availability is not a redistribution grant.

Inspected root and ten crate manifests. Direct third-party dependencies include Smithay, GTK4 and gtk4-layer-shell bindings, Wayland client/protocols, material-color-utilities-rust, font8x8, xcursor, image, winit, zbus, Rust utilities and native library interfaces. The resolved transitive list must come from Cargo.lock and Cargo metadata, including optional features and target-specific dependencies; this is not a license compatibility determination.

| External input | Current provenance | Outstanding |
| --- | --- | --- |
| Bibata cursors | Upstream v2.0.7; optional download, documented GPL-3.0 | Verify upstream notices, license preservation and archive digest policy |
| GoogleDot cursors | Upstream v2.0.0; optional download, documented GPL-3.0 | Same |
| gtk4-layer-shell native CI source | Upstream tag v1.0.4 in CI | Verify upstream license and pin immutable source digest/commit |
| Community rices and SDDM themes | Third-party metadata or local inputs | Verify terms per item before redistribution; QML/scripts remain executable content |

Do not infer the project license from cursor assets. Maintainer must confirm copyright authority and approve compatibility review before distributing packages or accepting contributions under stated terms. Generate a resolved dependency/license inventory, check bundled assets and notices, and preserve applicable license text. No license compliance claim is made here.


The resolved Cargo.lock is now committed. The license-inventory workflow exports declared Cargo license metadata for review; it is not a compatibility verdict. See [policy](../LICENSING.md).
