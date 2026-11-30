# Declarative Marmish metadata assembly

The flow owns startup, the exact selectors `release-info`, `--version`, `-V`, layout validation, and stdout, stderr and exit policies. Both version aliases pass the release document through the standard string-pointer and prefix operations. The Rust overlay resolves upstream entry points and the standard Rust provider pinned in Cargo. The generated frontend serves both executable names. The native worker supplies the sibling required by layout validation. [Flow](flow.json) · [Rust binding](rust.json) · [Inventory](inventory.json)

## Build and compare on Apple Silicon

For the historical procedure below, check out Marmish commit `e7b3e448fdcf5cfa5baf6dbc40aaa866e3612e28`. The current three-role application has its own [build instructions](full/README.md). Use Rust 1.97.1. Build the Oddlang compiler from commit `29ed069ab32ba0635dcd372d3045e7fbcfad7f2c` with `cargo +1.97.1 build --locked --bin oddlang`. Set `ODDLANG` to the resulting absolute executable path. Start the following commands in this directory with a fresh generated output path and an available locked dependency cache.

```sh
set -eu
export RUSTUP_TOOLCHAIN=1.97.1
export MARMISH_BUILD_COMMIT=af54339d250290490d62d4475a77539b7e739071
export CARGO_TARGET_DIR="$PWD/target/build"
target=aarch64-apple-darwin
mkdir -p target/qualification
q="$PWD/target/qualification"
"$ODDLANG" application build rust flow.json rust.json generated
cargo fetch --locked
cargo build --offline --locked --release --target "$target" --bin marmish-assembly
cp "$CARGO_TARGET_DIR/$target/release/marmish-assembly" "$q/"
# The root Cargo workspace and crates are identical to the pinned reference revision.
git diff --exit-code "$MARMISH_BUILD_COMMIT" HEAD -- ../../Cargo.toml ../../Cargo.lock ../../crates
cargo build --offline --locked --release --target "$target" --manifest-path ../../Cargo.toml \
  -p marmish-native --bin marmish --bin marmishd --bin marmish-worker
for name in marmish marmishd marmish-worker; do
  cp "$CARGO_TARGET_DIR/$target/release/$name" "$q/"
done
cp "$ODDLANG" "$q/oddlang"
ln -s "$(rustup which cargo)" "$q/cargo"
```

For exact-binary replay use the archived bindings directly. The runner checks every used input pin. For a rebuild, path, compiler profile and toolchain differences can change binary digests. Bind the new executable identities explicitly. The source pins, independent expected bytes, obligations and suite remain frozen.

```sh
# Exact-binary mode
"$ODDLANG" test run tests/suite.json tests/bindings.json --report "$q/exact.json"

# Rebuild mode (run separately from exact-binary mode)
binding=$(mktemp tests/.rebuild.XXXXXXXX)
trap 'rm -f "$binding"' EXIT
cp tests/bindings.json "$binding"
for name in candidate marmish marmishd worker compiler cargo; do
  file=$(jq -er --arg name "$name" '.artifacts[$name].path' "$binding")
  pin=$(shasum -a 256 "tests/$file" | cut -d' ' -f1)
  updated=$(jq --arg name "$name" --arg pin "$pin" '.artifacts[$name].sha256=$pin' "$binding")
  printf '%s\n' "$updated" > "$binding"
done
"$ODDLANG" test check tests/suite.json "$binding"
"$ODDLANG" test run tests/suite.json "$binding" --report "$q/rebuild.json"
```

The 17 expanded cases comprise 12 live reference comparisons, two unmatched-command checks against frozen literals, and three controls. Both aliases are executed after each successful field mutation. The tamper diagnostic belongs to the pinned Oddlang compiler. Compile-time build provenance is held constant between reference and candidate. All commands run with empty process environments inside fresh per-case layouts, except Cargo builds which use the deployment toolchain and build environment.

The archived handwritten verifier and its exact-binary and rebuild procedures remain available at commit `1e8b30928b7faa389b2c9063ae49b4b6748f2c4e`. [Original receipt](../../docs/validation/oddlang-release-info.json) · [Declarative receipt](../../docs/validation/oddlang-declarative-metadata.json) · [Suite](tests/suite.json)

[Build record and compiler pin](../../docs/validation/oddlang-metadata-build.json) · [Coverage by scenario and role](tests/coverage.md)
