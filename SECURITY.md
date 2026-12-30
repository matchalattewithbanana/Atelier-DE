# Security policy

Atelier-DE is experimental. There is no production-supported native login session or secure lock. Do not use it to protect an unattended desktop.

Report security defects privately via the repository's Security tab if private vulnerability reporting is available; otherwise contact a maintainer privately before opening a public issue. Include affected commit, reproduction, impact and redacted logs. Do not publish credentials, authentication material or other people's window titles. A public issue is appropriate for non-sensitive defects.

See [local IPC threat model](docs/IPC_SECURITY.md) and [session lock contract](docs/SESSION_LOCK.md). Physical and adversarial testing are release gates. No CI result certifies a secure session.

Do not execute untrusted rice scripts, QML themes or downloaded binaries. Metadata discovery and a successful archive validation do not establish trust. Administrative operations must remain explicit and separately authorized.
