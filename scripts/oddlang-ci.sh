#!/usr/bin/env bash
# Helpers for the isolated, nonpublishing Oddlang candidate workflow.
set -euo pipefail

root=$(pwd -P)
case ${1:?expected package, tools, or cli} in
  package)
    actual=$(rustc -vV | sed -n 's/^host: //p')
    test "$actual" = "$EXPECTED_TARGET"
    test "$(git rev-parse HEAD)" = "$MARMISH_BUILD_COMMIT"
    git diff --quiet HEAD --
    compiler_src="$RUNNER_TEMP/compiler-source"
    compiler_rev=6ba8b8e2704ca0b9715ea44b33826279c50f2ad8
    test "$(git -C "$root/.oddlang-compiler" rev-parse HEAD)" = "$compiler_rev"
    git clone --quiet --local --no-hardlinks "$root/.oddlang-compiler" "$compiler_src"
    git -C "$compiler_src" checkout --quiet --detach "$compiler_rev"
    compiler_target="$RUNNER_TEMP/compiler-target"
    CARGO_PROFILE_DEV_DEBUG=0 cargo build --locked --manifest-path "$compiler_src/Cargo.toml" \
      --target-dir "$compiler_target" --bin oddlang
    export CARGO_TARGET_DIR="$root/target"
    app="$root/oddlang/application/full"
    metadata="$root/oddlang/application"
    reference="$root/.oddlang-reference"
    reference_rev=af54339d250290490d62d4475a77539b7e739071
    test "$(git -C "$reference" rev-parse HEAD)" = "$reference_rev"
    "$compiler_target/debug/oddlang" application build rust "$metadata/flow.json" "$metadata/rust.json" "$metadata/generated"
    cargo build --locked --release --manifest-path "$metadata/Cargo.toml" --bin marmish-assembly
    "$compiler_target/debug/oddlang" application build rust "$app/flow.json" "$app/rust.json" "$app/generated"
    cargo build --locked --release --manifest-path "$app/Cargo.toml" --bins
    product="$RUNNER_TEMP/oddlang-product"
    directory="$RUNNER_TEMP/distribution"
    mkdir "$product" "$directory"
    for name in marmish marmishd marmish-worker; do cp "$CARGO_TARGET_DIR/release/$name" "$product/$name"; done
    # Remove the candidate output names so an absent oracle can never reuse them.
    # Cargo will recreate each executable from the independently checked-out manifest.
    for name in marmish marmishd marmish-worker; do unlink "$CARGO_TARGET_DIR/release/$name"; done
    cargo build --locked --release --manifest-path "$reference/Cargo.toml" -p marmish-native --bins
    if [[ $SIGNING == adhoc ]]; then
      for binary in "$product"/*; do
        codesign --force --sign - "$binary"
        codesign --verify --strict "$binary"
      done
    fi
    sh scripts/v02-inspect-native.sh "$product"
    python3 tools/marmish_native_licenses.py --root "$root" --work-dir "$RUNNER_TEMP/licenses" --output "$RUNNER_TEMP/THIRD-PARTY-LICENSES"
    target/release/marmish-release-tool package --input-dir "$product" --output-dir "$RUNNER_TEMP/native-assets" \
      --licenses "$RUNNER_TEMP/THIRD-PARTY-LICENSES" --signing "$SIGNING" --minimum "$MINIMUM"
    if [[ $EXPECTED_TARGET == x86_64-unknown-linux-gnu ]]; then
      mkdir "$RUNNER_TEMP/render-tool"
      cp target/release/marmish-release-tool "$RUNNER_TEMP/render-tool/"
    fi
    tar -C "$RUNNER_TEMP/native-assets" -cf "$directory/marmish-$EDITION-$EXPECTED_TARGET.tar" .
    mkdir "$RUNNER_TEMP/test-kit"
    tar -cf "$RUNNER_TEMP/test-kit/reference.tar" -C "$root/target/release" marmish marmishd marmish-worker marmish-assembly -C "$compiler_target/debug" oddlang
    jq -n --arg edition "$EDITION" --arg source "$MARMISH_BUILD_COMMIT" --arg target "$EXPECTED_TARGET" \
      --arg kit "$(shasum -a 256 "$RUNNER_TEMP/test-kit/reference.tar" | cut -d' ' -f1)" \
      --arg rustc "$(rustc -vV)" --arg node "$(node --version)" \
      --arg compiler "$(git -C "$compiler_src" rev-parse HEAD)" \
      --arg flow "$(shasum -a 256 "$app/flow.json" | cut -d' ' -f1)" \
      --arg lock "$(shasum -a 256 "$app/Cargo.lock" | cut -d' ' -f1)" \
      '{edition:$edition,referenceKitSha256:$kit,rustc:$rustc,node:$node,source:$source,target:$target,compiler:$compiler,flowSha256:$flow,cargoLockSha256:$lock,
        referenceSource:"af54339d250290490d62d4475a77539b7e739071",roles:{marmish:"Oddlang assembly",marmishd:"Oddlang assembly","marmish-worker":"Oddlang assembly"}}' > "$directory/build.json"
    # Freeze both channels and status from the independently built upstream frontends.
    oracle="$directory/oracle"
    mkdir "$oracle"
    for binary in marmish marmishd; do
      for operation in release-info --version -V --help; do
        status=0
        env -i "$root/target/release/$binary" "$operation" > "$oracle/$binary.$operation.stdout" 2> "$oracle/$binary.$operation.stderr" || status=$?
        printf '%s\n' "$status" > "$oracle/$binary.$operation.status"
      done
    done
    git diff --quiet HEAD --
    (cd "$directory" && shasum -a 256 "marmish-$EDITION-$EXPECTED_TARGET.tar" build.json oracle/* > SHA256SUMS)
    ;;
  tools)
    cargo build --locked --release -p marmish-native --features installed-checks \
      --bin marmish-installed-check --bin marmish-installed-fixture --bin marmish-release-tool
    npm ci --prefix tools/v02-actions --ignore-scripts
    harness=$(node --input-type=module -e 'import {sourceDigest} from "./tools/v02-actions/workflow.mjs"; console.log(sourceDigest(process.env.GITHUB_SHA))')
    mkdir "$RUNNER_TEMP/tooling-input"
    for binary in marmish-installed-check marmish-installed-fixture; do
      cp "target/release/$binary" "$RUNNER_TEMP/tooling-input/$binary"
      if [[ "$EXPECTED_TARGET" == aarch64-apple-darwin ]]; then
        codesign --force --sign - "$RUNNER_TEMP/tooling-input/$binary"
        codesign --verify --strict "$RUNNER_TEMP/tooling-input/$binary"
      fi
    done
    target/release/marmish-release-tool package-tooling --input-dir "$RUNNER_TEMP/tooling-input" \
      --output-dir "$RUNNER_TEMP/installed-tools" --harness-sha256 "$harness"
    ;;
  declarative)
    app="$root/oddlang/application"
    q="$app/target/qualification"
    mkdir -p "$q"
    expected_kit=$(jq -er .referenceKitSha256 "$RUNNER_TEMP/distribution/build.json")
    test "$(shasum -a 256 "$RUNNER_TEMP/test-kit/reference.tar" | cut -d' ' -f1)" = "$expected_kit"
    tar xf "$RUNNER_TEMP/test-kit/reference.tar" -C "$q"
    ln -s "$(rustc --print sysroot)/bin/cargo" "$q/cargo"
    cd "$app"
    cargo fetch --locked
    export CARGO_TARGET_DIR="$RUNNER_TEMP/control-target"
    suite=$(mktemp tests/.suite.XXXXXXXX)
    bindings=$(mktemp tests/.bindings.XXXXXXXX)
    trap 'rm -f "$suite" "$bindings"' EXIT
    archived=../../docs/validation/oddlang-release-info.json
    # Vary only the target and source stamp specified by this deployment.
    # Every other literal and the live comparison remain independent witnesses.
    jq --arg target "$EXPECTED_TARGET" --arg sha "$GITHUB_SHA" \
       --arg oldTarget "$(jq -er .target "$archived")" --arg oldSha "$(jq -er .upstreamRevision "$archived")" \
       '(.cases[].steps[] | select(.kind=="expect") | .stdout) |= (split($oldTarget)|join($target)|split($oldSha)|join($sha))' tests/suite.json > "$suite"
    jq --arg target "$EXPECTED_TARGET" --arg sha "$GITHUB_SHA" \
      '.builds.release.target=$target | .builds.release.env.MARMISH_BUILD_COMMIT=$sha' tests/bindings.json > "$bindings"
    for name in candidate marmish marmishd worker compiler cargo; do
      file=$(jq -er --arg name "$name" '.artifacts[$name].path' "$bindings")
      pin=$(shasum -a 256 "tests/$file" | cut -d' ' -f1)
      updated=$(jq --arg name "$name" --arg pin "$pin" '.artifacts[$name].sha256=$pin' "$bindings")
      printf '%s\n' "$updated" > "$bindings"
    done
    "$q/oddlang" test run "$suite" "$bindings" --report "$RUNNER_TEMP/declarative.json"
    ;;
  full-conformance)
    ref="$RUNNER_TEMP/full-reference"
    mkdir "$ref"
    expected_kit=$(jq -er .referenceKitSha256 "$RUNNER_TEMP/distribution/build.json")
    test "$(shasum -a 256 "$RUNNER_TEMP/test-kit/reference.tar" | cut -d' ' -f1)" = "$expected_kit"
    tar xf "$RUNNER_TEMP/test-kit/reference.tar" -C "$ref"
    bash oddlang/application/full/tests/run.sh "$ref/oddlang" "$RUNNER_TEMP/test-product" "$ref" "$RUNNER_TEMP/full-product.json"
    ;;
  cli|stage)
    oracle="$RUNNER_TEMP/distribution/oracle"
    if [[ $1 == cli ]]; then (cd "$RUNNER_TEMP/distribution" && shasum -a 256 -c SHA256SUMS); fi
    manifest=$(find candidate-assets -type f -name '*.manifest')
    test -f "$manifest"
    version=$(awk '$1=="version" {print $2}' "$manifest")
    test "$(awk '$1=="commit" {print $2}' "$manifest")" = "$MARMISH_BUILD_COMMIT"
    if [[ $1 == cli ]]; then
      actual_edition=$(jq -er .edition "$RUNNER_TEMP/distribution/build.json")
      [[ $actual_edition == "$version"-odd.* && ${actual_edition#"$version"-odd.} =~ ^[0-9]+$ ]]
    fi
    test "$(awk '$1=="target" {print $2}' "$manifest")" = "$EXPECTED_TARGET"
    bin="$RUNNER_TEMP/test-product"
    mkdir "$bin"
    for binary in marmish marmishd marmish-worker; do
      source_file="$root/candidate-assets/$binary-$version-$EXPECTED_TARGET"
      wanted=$(awk -v binary="$binary" '$1=="file" && $5==binary {print $2}' "$manifest")
      test "$(shasum -a 256 "$source_file" | cut -d' ' -f1)" = "$wanted"
      cp "$source_file" "$bin/$binary"
      chmod 0555 "$bin/$binary"
    done
    if [[ $1 == stage ]]; then exit 0; fi
    errors=0
    for binary in marmish marmishd; do
      for operation in release-info --version -V --help; do
        status=0
        env -i "$bin/$binary" "$operation" > "$RUNNER_TEMP/stdout" 2> "$RUNNER_TEMP/stderr" || status=$?
        for stream in stdout stderr; do
          cmp "$RUNNER_TEMP/$stream" "$oracle/$binary.$operation.$stream" || { echo "::error::$binary $operation $stream mismatch"; errors=1; }
        done
        test "$status" = "$(cat "$oracle/$binary.$operation.status")" || { echo "::error::$binary $operation status $status differs"; errors=1; }
      done
    done
    exit "$errors"
    ;;
  *) exit 64 ;;
esac
