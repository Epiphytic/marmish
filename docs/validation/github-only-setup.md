# GitHub-only setup validation

The Linux AMD64 validation downloaded the public GitHub bootstrap and compared
it byte for byte with the tracked v0.3.1 installer. A disposable, file-backed
quickstart completed and the installed CLI reported `marmish-native 0.3.1`.
A separate initial install and repeat update both reported v0.3.1 active.

The revised HTTPS supervisor passed a real Linux AMD64 cell in 24.673 seconds.
The local context used the v0.3.1 tag's source and the SHA256 pins extracted by
comparing the public bootstrap to the tagged template. The schema 2 report
verified the bootstrap, installed manifest and binaries, setup, repeat setup,
installer status, release provenance, process shutdown, profile lease release
and owned-state cleanup. This exercised the real downloads and installed
programs with a locally constructed context. GitHub Actions candidate resolution
and the three-platform rollup were checked separately by the supervisor tests.

All 27 HTTPS supervisor tests, 18 publisher tests and 12 lifecycle tooling tests
passed. The workflow YAML and artifact selector covered all three targets and
excluded wrong attempts and non-cell artifacts. The locked Rust check for
`marmish-installed-check` with `installed-checks` and the staged code ontology
check passed.

Two release-automation test failures reproduced on the unchanged base
`3a9429b08929610dfd28b9d0489cc3b6f81d6fef`. The benchmark test's expected input
set lacks `native_self_hosted`. The repair is tracked as `marmish-nj3`.

The new workflow applies to future candidates. The previous GitHub quickstarts
on Linux AMD64, Linux ARM64 and macOS ARM64 remain recorded in the historical
[v0.3.1 HTTPS installer run](https://github.com/Epiphytic/marmish/actions/runs/45729584608).
