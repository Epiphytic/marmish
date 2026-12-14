# Static Linux design review

Claude Code Opus approved the [revised phase design](../phases/static-linux-install.md)
on December 11, 2026. The review included the updated default glibc check and
the high-level plan. Agy Gemini 4 Neon High ran first. Its headless invocation
required a command permission and produced no verdict.

The first Opus review requested evidence for runner admission, a single musl
startup object set, exact manifest pins and candidate provenance, and
install-variant checks under the prefix lock. The revised design builds on
the existing Linux release runner slots. It uses Zig for C compilation and
archives, with Rust's musl startup objects in the final link. The native
installer checks recovered state before authorizing any automatic variant
switch. Release verification binds the exact five-target layout to the
candidate Git tree.

The review requested documenting older installers' refusal of a receipt with
a musl slot, testing refusal without modification, keeping Zig caches in job
scratch, and recording the build toolchain and its verified hashes. Hosts
that cannot report a glibc version can explicitly request the static build.
