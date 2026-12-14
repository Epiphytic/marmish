# Embedded keyring source validation

The Linux x86-64 GNU build passed focused Rust vault and identity tests
(7), the full native library test suite (676 passed, 3 ignored), Clippy,
packaged installer quickstart in both embedded and file modes, and the
installed PTY lifecycle check against an explicitly selected White Noise WSS
relay. The PTY check covered hidden input, cancellation and restoration,
incorrect credentials, foreground unlock, daemon reuse and independent named
profiles. Disposable profiles and keys were used.

The released v0.3.2 CLI and daemon rejected an embedded profile with
`invalid_manifest`. Snapshots confirmed unchanged file inventory, modes and
contents. Recovery fixtures exercised interruption on both sides of public
identity creation and an atomic manifest rename failure. Package license
inventory generation, workflow lint, shell syntax and 41 release-tool tests
passed. Isolated Linux musl vault and prompt fixtures passed. macOS ARM64 and
Linux ARM64 installed package qualification remains pending.

Stripped unoptimized GNU x86-64 builds with Rust 1.97.1 increased by 1,851,552
bytes for the CLI, 1,852,576 bytes for the daemon and 247,168 bytes for the
worker. These measurements apply to the local debug-profile binaries.
