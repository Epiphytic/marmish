# Declarative metadata verifier review

Claude Code reviewed the metadata migration on 2026-11-30. The first review covered the historical and successor receipts, suite, contract, bindings, flow and phase design. It found a mutable compiler symlink, incomplete build provenance, and ambiguity between historical rebuild and exact-binary verification.

The compiler used for the successor receipt was rebuilt from a detached, pinned source revision and copied as an ordinary executable. The build record now identifies both source trees, the toolchain, the generated source and binary pins, verification modes and independent expected outcomes. The phase document distinguishes the source controls from distribution checks.

Claude Code's second review found no blocker to the metadata-only migration. It independently checked the input and report digests, and asked for an explanation of differing exact-replay report hashes and the clean-checkout identity. An exhaustive field comparison found only the two rebuilt mutation binary hashes differed. The build record gives the compared checkout and binding revisions. The reviewer did not run live tests. The runtime evidence comes from the verifier runs. [Build record](../validation/oddlang-metadata-build.json) · [Metadata report](../validation/oddlang-declarative-metadata.json)
