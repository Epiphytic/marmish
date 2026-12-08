# Review of native copy CLI dispatch

Agy approved the [design](../phases/copy-cli-dispatch.md) in
`36b7e893-a5cd-432f-acff-aef7d9bd4526` and the integrated source in
`83c283cd-6937-4755-8b05-d57a5dc8fc81`. It checked all copy options, the
signal and target resolution order, and receipt validation and output. Its
seven independently rerun tests passed in the account's default review mode.

Linux AMD64 passed 61 locked CLI tests, 14 actual helper and local transfer
cases, authenticated stream replay and grant withdrawal, and copy rejection
for the wrong binding and withdrawn grants. The copy suite skipped its two
opt-in cases, the helper subprocess entrypoint and the greater-than-65-MiB
qualification. The strict native library Clippy check and changed-file
Rustfmt check passed. The repo-wide baseline already had formatting drift in
three untouched Rust files. Ripwire reported zero gating regressions and
one unused-method finding for the new `CopyArgs::options` method. The
compiled Put/Get dispatch calls that method directly.
