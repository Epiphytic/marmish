# Marmish application assembly

The Oddlang graph owns the exact `release-info`, `--version` and `-V` routes for the client and daemon. It initializes process limits, dispatches the argument, requests executable layout validation, calls the release metadata operation and routes its text to stdout with a trailing newline. Startup and layout failures have explicit stderr and exit paths. The reusable [release metadata library](libraries/release.json) declares the text result and terminal outcomes. The flow imports it by digest. For each version alias the graph sends metadata text to the local `assembly-text` library, selects the `/version` field and supplies the display prefix. Both version routes run before any worker layout check. The Rust binding maps four operation IDs to public functions in three local crates. Cargo resolves those imports through local paths. [Flow graph](flow.json) · [Rust binding](rust.json) · [Application inventory](inventory.json)

## Build and compare

Build [Oddlang revision 9da0de7](https://github.com/Epiphytic/oddlang/tree/9da0de7c46d5122fef72ccf5ca2519421c4a176c) with `cargo +1.96.1 build --locked --bin oddlang` from that checkout. Set `ODDLANG` to the absolute path of its `target/debug/oddlang` executable. The following commands start in this directory in a fresh checkout. The output directory `generated` must be absent. The reference observation used Apple Silicon macOS and Rust 1.97.1. Use a populated Cargo cache for the offline builds.

```sh
set -eu
reference_commit=af54339d250290490d62d4475a77539b7e739071
target=aarch64-apple-darwin
export MARMISH_BUILD_COMMIT="$reference_commit"
export CARGO_TARGET_DIR="$(pwd)/target"
"$ODDLANG" application check flow.json
"$ODDLANG" application build rust flow.json rust.json generated
cargo +1.97.1 test --locked --offline -p assembly-text
cargo +1.97.1 build --release --locked --offline --target "$target" \
  --bin marmish-assembly --example verify-assembly
cargo +1.97.1 build --release --locked --offline --target "$target" \
  --manifest-path ../../Cargo.toml -p marmish-native \
  --bin marmish --bin marmishd --bin marmish-worker

bin="$CARGO_TARGET_DIR/$target/release"
stage=$(mktemp -d)
trap 'rm -r "$stage"' EXIT
"$bin/examples/verify-assembly" "$bin" "$bin/marmish-assembly" "$stage/work" \
  ../../docs/validation/oddlang-release-info.json "$ODDLANG" rebuild
```

The verifier checks the archived source and lockfile hashes, regenerates two variants that select different metadata fields, and rejects a library whose bytes differ from its import pin. It compares exit codes and both output streams against the receipt. Use `exact-binaries` as the final argument to require the archived executable hashes as well. Rebuilding in a different directory can change those hashes.

Both executable names share these routes. The sibling worker comes from the native package and supplies the on-disk layout checked by the library. The replay runs each executable with an empty environment. It compares stdout, stderr and exit status for all three exact arguments on both the valid sibling layout and the missing-worker layout. It separately checks the generated role’s unmatched argument diagnostic. Other arguments receive an assembly-specific rejection. Global options, general CLI parsing, the startup reporter, asynchronous runtime and worker dispatch still require their own flows and evidence. A release-info serialization failure is modeled from the upstream frontend diagnostic and has no runtime witness. [Validation receipt](../../docs/validation/oddlang-release-info.json)
