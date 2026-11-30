# Oddlang application assembly design review

Claude Code, 2026-11-30. Scope: local release metadata assembly on the upstream branch.

**Verdict: APPROVE**

I found no blockers. The increment is small enough to finish, its comparison can be checked, and it is consistent with upstream:

- `marmish_native::release_info` is public (`crates/marmish-native/src/lib.rs:41`). Upstream `release-info` for both client and daemon prints `compiled_release_metadata()` as JSON and exits 0 (`crates/marmish-native/src/cli.rs:360-367`). The daemon binary takes this route rather than launching, because `is_daemon` is false when a command is given (`cli.rs:311-314`).
- The output depends only on `CARGO_PKG_VERSION`, `MARMISH_BUILD_TARGET`, `MARMISH_BUILD_COMMIT` and fixed format constants (`native_manifest.rs:52-66`). So the design's rule of using the same target and build-commit inputs is enough to make the comparison deterministic.

Three things the implementation and its evidence need to get right. None of them requires changing the design:

1. **Upstream checks the executable's location before printing.** Before it reaches `run`, upstream calls `native_layout::resolve(current_exe)` (`cli.rs:1274-1286`). That check needs sibling `marmish` and `marmish-worker` executables next to the binary. It also runs `StartupReporter::take_from_env`. The generated caller skips both. The upstream observation must therefore come from a valid location (an installed prefix, or a target directory with all three binaries side by side) with no startup-reporter environment set. Record the missing location check under the startup gap, not as parity.
2. **Upstream's two serialization errors differ.** The CLI path reports `report_encoding`, while `release_info()` reports `release_metadata`. The design already lists output errors as a gap, so the evidence should not claim the error paths match.
3. **The workspace has to exclude the example.** If the example's manifest sits under the repo root, Cargo will treat it as part of the workspace unless the root `Cargo.toml` excludes it or the manifest declares its own empty `[workspace]`. Also, `[patch]` and the lockfile are not inherited, so they must be copied and the build run with `--locked` for "frozen" to actually hold.

## Version-flow addendum

**APPROVE**

I checked the paragraph's claims against upstream, and they hold:

- **Precedence:** `--version` and `-V` come from clap's `#[command(version)]` (`crates/marmish-native/src/cli.rs:38`). Clap parses in `parse_public` (`cli.rs:1238`), before the layout is resolved (`cli.rs:1274`). `DisplayVersion` exits 0 (`cli.rs:1147-1156`). So the version is printed on both valid and missing-worker layouts, as the paragraph says.
- **Both frontends:** `marmish.rs` and `marmishd.rs` both call `cli::main` with the same `Args`. They differ only in `daemon_binary`, which does not affect the version path.
- **Data source:** the `version` field in `compiled_release_metadata()` is `env!("CARGO_PKG_VERSION")` from the same `marmish-native` crate that clap reads (`native_manifest.rs:55`). So `/version` from the pinned release-info operation gives the same value clap prints, and nothing has to be copied from upstream.
- **Scope:** binding only the two exact spellings fits the earlier rule that other parser behavior stays a gap. Forms like `--debug --version` stay unmodeled, and that is consistent with that rule.

One non-blocking point: clap prints `<name> <version>\n`, and I couldn't confirm from this source alone where `<name>` comes from. It is either the package name or the file name of argv[0]. If it is argv[0], a fixed prefix supplied by the graph only matches when the binary is run under its installed name. The planned comparison of both frontends will show which it is. If it does come from argv[0], record running the binary under a different name as a gap.
