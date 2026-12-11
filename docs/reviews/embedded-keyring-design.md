# Embedded keyring design review

Claude Code with Opus approved Phase 1 on 2026-12-11 after reviewing the
[phase plan](../phases/embedded-keyring-and-static-linux.md). Agy with Gemini 4
Neon High was attempted first. The headless review refused repository commands
and the inline retry timed out. Claude's repository review also timed out. Its
read-only inline review provided findings, followed by approval in plan mode.

The initial review required proof that v0.3.2 rejects the new backend before
opening a provider and a recovery policy for setup interrupted after writing an
unbound ring. The released source declares a required two-variant backend enum.
Deserializing an unknown value returns `invalid_manifest`. The plan requires
testing the actual previous binaries against a new profile. An interrupted
setup reopens the original credential pair. If the passphrase is lost, setup
with a fresh name leaves the original profile intact.

The follow-up accepted the new backend's fail-closed behavior and persistence
ordering. The plan pins oo7 0.7.3 and records its single 0600 temporary write,
file sync, target check and rename. Marmish adds directory sync before
committing the public binding. The plan also incorporates controlling-terminal
input, short-lived passphrase and derived-key buffers, core-dump suppression
and foreground restart requirements.

Phase 2 still requires its own design verdict. Its scope now includes upgrade
variant persistence, a glibc compatibility hint, DNS and trust roots, static
benchmark results and daemon ownership on rollback.
