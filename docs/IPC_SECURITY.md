# Native local IPC threat model

This review covers the workspace-control datagram and task inventory in `crates/compositor/src/workspace_control.rs`, `crates/config/src/tasks.rs`, `crates/config/src/lib.rs` and `crates/shell/src/task_backend.rs`. It is not a whole-system security audit.

## Current boundary

- Display names are restricted to alphanumerics, hyphen and underscore; XDG_RUNTIME_DIR must be absolute. The control socket and workspace-state file are set to mode 0600. Task inventory uses a temporary file and atomic replacement.
- The command reader processes at most 32 datagrams per poll, accepts workspace numbers 1–4 or an exact 25-byte activation packet, and ignores commands while desktop input is unavailable.
- The task snapshot exposes titles, client-controlled app IDs, workspace and focus state. It bounds entries and size; app IDs are not authentication. The session identifier is included in the snapshot and protects against stale activation across sessions, not malicious peers.
- The task reader checks owner/mode/type/size on the opened descriptor, rejects final-component symlinks, and uses a bounded read. This is defense in depth, not protection from a process with the same UID or control of an ancestor directory.

## Remaining risks and release requirements

| Threat | Required mitigation or decision |
| --- | --- |
| Same-UID application reads titles or activates tasks | Decide which clients may see metadata or mutate state; use a compositor-issued private capability/channel for privileged shell actions, or explicitly document a trusted desktop-user API. Do not rely on UID or app ID alone. |
| Insecure runtime directory, replacement and bind races | Validate actual runtime directory ownership and permissions, use descriptor-relative operations where appropriate and test cleanup ownership. |
| Flooded datagrams and costly malformed inputs | Test fairness, queue pressure and bounded parsing; avoid unbounded logs or resource growth. |
| Locked-session leakage or activation | Gate commands and inventory publication on the actual protection lifecycle; examine previously published data, data offers and lock recovery. Keep the lock global disabled until accepted. |
| Privilege escalation through manager or recovery helper | Keep privileged actions outside user IPC; fixed trusted paths and explicit authentication; separately review PAM and administrator paths. |

Linux peer credentials can distinguish users, not trusted applications within the same UID. A secret serialized in a readable snapshot is not an authorization token. Any production access model must specify supported sandbox assumptions, revocation, session lifetime, protocol versioning, and negative tests. Standard Wayland mechanisms should replace private IPC where they meet the same requirements.

## Regression coverage

The inventory reader regression covers private regular files, symlinks, directories, broad permissions and oversize files. Existing activation tests exercise packet shape and stale-session rejection. These tests are not proof of complete IPC security.
