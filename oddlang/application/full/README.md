# Build the three Marmish executables from Oddlang

Use Oddlang commit `6ba8b8e2704ca0b9715ea44b33826279c50f2ad8` and the repository's pinned Rust toolchain. Run these commands in this directory with ODDLANG set to the compiler executable.

```sh
"$ODDLANG" application build rust flow.json rust.json generated
cargo build --release --locked --bins
```

The frontend graph selects each command and controls startup, shutdown and exit status for both executable names. The worker graph controls initialization and handoff. Rust overlays bind the graphs to the native crate in this checkout. The public entry points under `crates/marmish-native/src/cli/assembly` and `worker_entry.rs` are handwritten. Oddlang generates the three binary entry points.

To compare a build against the original, build the three native binaries from Marmish commit `af54339d250290490d62d4475a77539b7e739071` in a separate checkout with the same build stamp, version and target. Pass both binary directories to the test runner:

```sh
bash tests/run.sh "$ODDLANG" "$CANDIDATE_DIR" "$REFERENCE_DIR" "$REPORT"
```

The portable suite expands to 341 local CLI and worker cases. Live peer and platform credential tests are separate qualification gates.
