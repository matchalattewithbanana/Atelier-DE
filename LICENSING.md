# Atelier licensing policy

The maintainer has selected **GPL-3.0-or-later** for Atelier-owned core software. This grant applies only to material the relevant copyright holders have authority to license under these terms. See [LICENSE](LICENSE) for the complete GNU GPL version 3 text and the version-or-later option.

This is a proposed adoption pending provenance review. Before merging, confirm the rights to license existing contributions; resolve any unverified or incompatible code, artwork, fonts and other assets. No blanket claim is made over third-party material. Existing upstream notices and terms take precedence for their respective files. See [third-party notices](THIRD_PARTY_NOTICES.md).

Independent applications communicating via standard interfaces do not automatically become GPL-covered solely by communicating with Atelier. Combined or derivative works require case-specific analysis.

Future independently authored SDKs or integration libraries may use MIT OR Apache-2.0, and original artwork may use CC-BY-SA-4.0, only when explicitly identified and licensed by their holders. This policy does not yet apply those licenses to any existing paths. Community content retains its creator's terms.

Commercial distribution is permitted subject to applicable license obligations, including corresponding source and notices where required. Branding is addressed separately in [TRADEMARK.md](TRADEMARK.md); it does not restrict rights granted by software licenses.

## Adoption gate

- Confirm ownership and contributor consent where required; do not infer authority from repository administration.
- Review copied, adapted, generated and vendored material and record file-level provenance.
- Verify compatibility of the resolved dependency graph and any redistributed binaries or assets.
- Complete SPDX/REUSE annotations with verified rights holders and exceptions, and retain required texts.
- Enable enforced license checks only after the inventory is accurate; do not hide unresolved items behind blanket annotations.
